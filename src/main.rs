//! The `komp` command.

use komp::{compress, drill, guard, input, mcp};

const HELP: &str = "\
komp — compress DevOps/Kubernetes logs into a short summary for Claude

USAGE:
    komp              compress the logs on your clipboard
    komp <file>       compress a log file
    komp -            compress standard input   (kubectl logs api | komp -)
    komp serve        run as an MCP server on stdio (Claude Code starts this)
    komp hook         stop chat messages with pasted logs (Claude Code hook)
    komp --help       show this help
    komp --version    show the version

OPTIONS (before the file, or with no file for the clipboard):
    --ids             number each summary entry (#1, #2 …)
    --entry N         show the original lines behind entry #N instead of the summary
    --offset N        with --entry: skip the first N matching lines
    --limit N         with --entry: show at most N lines (default 20, at most 100)
    --contains TEXT   with --entry: only lines containing TEXT, ignoring case

Secrets and personal data are removed first, on this machine. Clipboard text
that does not look like logs is refused.

The summary goes to stdout; the before/after size goes to stderr.";

/// What the command line asked for, apart from the subcommands.
#[derive(Default)]
struct Args {
    source: Option<String>,
    ids: bool,
    drill: Option<drill::Request>,
}

fn usage_error(message: &str) -> ! {
    eprintln!("komp: {message}. Run komp --help to see the options.");
    std::process::exit(2);
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Args {
    let mut parsed = Args::default();
    let mut request = drill::Request::default();
    let (mut entry, mut drill_option) = (None, None);
    let number = |name: &str, value: Option<String>| -> usize {
        value.and_then(|v| v.parse().ok()).unwrap_or_else(|| usage_error(&format!("{name} needs a number")))
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ids" => parsed.ids = true,
            "--entry" => entry = Some(number("--entry", args.next())),
            "--offset" => (request.offset, drill_option) = (number("--offset", args.next()), Some("--offset")),
            "--limit" => (request.limit, drill_option) = (Some(number("--limit", args.next())), Some("--limit")),
            "--contains" => {
                let text = args.next().unwrap_or_else(|| usage_error("--contains needs some text"));
                (request.contains, drill_option) = (Some(text), Some("--contains"));
            }
            "-" if parsed.source.is_none() => parsed.source = Some(arg),
            option if option.starts_with('-') => usage_error(&format!("unknown option {option}")),
            _ if parsed.source.is_some() => usage_error("give at most one file"),
            _ => parsed.source = Some(arg),
        }
    }
    match (entry, drill_option) {
        (Some(entry), _) => parsed.drill = Some(drill::Request { entry, ..request }),
        (None, Some(option)) => usage_error(&format!("{option} only works with --entry")),
        (None, None) => {}
    }
    parsed
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("-h" | "--help") => {
            println!("{HELP}");
            return;
        }
        Some("-V" | "--version") => {
            println!("komp {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("serve") => {
            if let Err(e) = mcp::serve() {
                eprintln!("komp: {e}");
                std::process::exit(1);
            }
            return;
        }
        Some("hook") => {
            // A hook problem must never get in the way of an ordinary message.
            if let Some(block) = input::stdin().ok().and_then(|event| guard::prompt_hook(&event)) {
                println!("{block}");
            }
            return;
        }
        _ => {}
    }

    let args = parse_args(std::env::args().skip(1));
    let raw = match args.source.as_deref() {
        Some("-") => input::stdin(),
        Some(path) => input::file(path),
        None => input::clipboard(),
    };

    // Only the clipboard can hold something the user did not mean to share.
    let require_logs = args.source.is_none();
    let checked = match raw.and_then(|text| guard::check(&text, require_logs)) {
        Ok(checked) => checked,
        Err(message) => {
            eprintln!("komp: {message}");
            std::process::exit(1);
        }
    };
    let options = compress::Options { entry_ids: args.ids || args.drill.is_some(), ..Default::default() };
    let summary = compress::compress(&checked.text, &options);

    match &args.drill {
        Some(request) => match drill::page(&checked.text, &summary, request) {
            Ok(page) => {
                println!("{}", page.text);
                eprintln!("{}", checked.report.line());
            }
            Err(message) => {
                eprintln!("komp: {message}");
                std::process::exit(1);
            }
        },
        None => {
            println!("{}", guard::redact(&summary.text).text);
            eprintln!("{}", summary.stats_line());
            eprintln!("{}", checked.report.line());
        }
    }
}
