//! Drill-down: show the original log lines behind one summary entry.
//!
//! A summary says `#3 10:04:06–10:06:50 ERROR query failed … ×200`. When Claude needs to
//! see what those 200 lines really looked like, it asks for entry 3 and gets a small,
//! numbered page of them. The text comes from the same privacy-checked input the summary
//! was built from, and the page is checked again before it is returned.

use crate::compress::Summary;
use crate::guard;
use std::ops::Range;

/// Lines shown when the caller does not ask for a number.
pub const DEFAULT_LIMIT: usize = 20;
/// Most lines one request can return.
pub const MAX_LIMIT: usize = 100;
/// Longest single line shown.
const MAX_LINE_CHARS: usize = 1_000;
/// Most characters one page can hold, about 3,000 tokens.
const MAX_PAGE_CHARS: usize = 12_000;
/// Longest text filter accepted.
pub const MAX_FILTER_CHARS: usize = 200;

/// Which lines of an entry to show.
#[derive(Debug, Default, Clone)]
pub struct Request {
    /// 1-based entry number from the summary.
    pub entry: usize,
    /// Matching lines to skip before the page starts.
    pub offset: usize,
    /// Lines to show (clamped to 1..=MAX_LIMIT).
    pub limit: Option<usize>,
    /// Keep only lines containing this text, ignoring case.
    pub contains: Option<String>,
}

/// One page of an entry's lines, ready to show.
pub struct Page {
    pub text: String,
    pub privacy: guard::Report,
}

/// Show the lines behind one entry of `summary`, which was built from `checked_text`.
pub fn page(checked_text: &str, summary: &Summary, request: &Request) -> Result<Page, String> {
    let count = summary.entries.len();
    if count == 0 {
        return Err("this summary has no numbered entries: the input was short, so it was returned unchanged".into());
    }
    let Some(ranges) = request.entry.checked_sub(1).and_then(|i| summary.entries.get(i)) else {
        return Err(format!("entry {} does not exist: this summary has entries 1 to {count}", request.entry));
    };
    let filter = match request.contains.as_deref().map(str::trim) {
        Some(f) if f.chars().count() > MAX_FILTER_CHARS => {
            return Err(format!("the text filter is longer than {MAX_FILTER_CHARS} characters"));
        }
        Some("") | None => None,
        Some(f) => Some(f.to_lowercase()),
    };
    let limit = request.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let all: Vec<&str> = checked_text.lines().collect();
    let matching: Vec<usize> = line_numbers(ranges, all.len())
        .filter(|&i| !all[i].trim().is_empty())
        .filter(|&i| filter.as_ref().is_none_or(|f| all[i].to_lowercase().contains(f)))
        .collect();

    let total = matching.len();
    let mut body = String::new();
    let mut shown = 0;
    for &i in matching.iter().skip(request.offset).take(limit) {
        let line = format!("{:>6}  {}\n", i + 1, shorten(all[i], MAX_LINE_CHARS));
        if shown > 0 && body.chars().count() + line.chars().count() > MAX_PAGE_CHARS {
            break;
        }
        body.push_str(&line);
        shown += 1;
    }

    let what = match &filter {
        Some(_) => {
            let verb = if total == 1 { "line contains" } else { "lines contain" };
            format!("{total} {verb} {:?}", request.contains.as_deref().unwrap_or("").trim())
        }
        None if total == 1 => "1 line".to_string(),
        None => format!("{total} lines"),
    };
    let mut text = format!("[komp] entry #{} · {what}", request.entry);
    if shown == 0 {
        text.push_str(if total == 0 { " · nothing to show\n" } else { " · the offset is past the last line\n" });
    } else {
        let first = request.offset + 1;
        text.push_str(&format!(" · showing {first}–{} (left: line number in the input)\n", first + shown - 1));
        text.push_str(&body);
        let next = request.offset + shown;
        if next < total {
            text.push_str(&format!("[komp] {} more: ask again with offset {next}\n", total - next));
        }
    }

    let checked = guard::redact(text.trim_end());
    Ok(Page { text: checked.text, privacy: checked.report })
}

/// Every input line index the ranges cover, in log order, each once.
fn line_numbers(ranges: &[Range<usize>], len: usize) -> impl Iterator<Item = usize> + '_ {
    let mut last = None;
    ranges.iter().flat_map(move |r| r.start.min(len)..r.end.min(len)).filter(move |&i| {
        let new = last.is_none_or(|l| i > l);
        if new {
            last = Some(i);
        }
        new
    })
}

fn shorten(line: &str, max: usize) -> String {
    match line.char_indices().nth(max) {
        Some((cut, _)) => format!("{}… [{} more characters]", &line[..cut], line[cut..].chars().count()),
        None => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compress::{Options, compress};

    /// The number of the first entry whose line contains `text`.
    fn entry_with(summary: &Summary, text: &str) -> usize {
        let line = summary.text.lines().find(|l| l.starts_with('#') && l.contains(text)).unwrap();
        line[1..line.find(' ').unwrap()].parse().unwrap()
    }

    fn summary_of(text: &str) -> Summary {
        compress(text, &Options { entry_ids: true, passthrough_small: false, ..Options::default() })
    }

    fn outage() -> String {
        let mut log = String::new();
        for i in 0..30 {
            log.push_str(&format!("2026-11-18T10:00:{i:02}Z INFO GET /health status=200\n"));
            if i % 3 == 0 {
                log.push_str(&format!("2026-11-18T10:00:{i:02}Z ERROR db refused host=10.0.0.{}\n", i % 2));
            }
        }
        log
    }

    #[test]
    fn numbers_entries_and_returns_their_original_lines() {
        let log = outage();
        let summary = summary_of(&log);
        assert!(summary.text.contains("#1 ") && summary.text.contains("#2 "), "{}", summary.text);
        let entry = entry_with(&summary, "ERROR");

        let page = page(&log, &summary, &Request { entry, limit: Some(3), ..Default::default() }).unwrap();
        assert!(page.text.starts_with(&format!("[komp] entry #{entry} · 10 lines · showing 1–3")), "{}", page.text);
        assert!(page.text.contains("     2  2026-11-18T10:00:00Z ERROR db refused host=10.0.0.0"), "{}", page.text);
        assert!(page.text.contains("7 more: ask again with offset 3"), "{}", page.text);
        assert!(!page.text.contains("INFO"), "{}", page.text);
    }

    #[test]
    fn pages_filters_and_reports_the_end() {
        let log = outage();
        let summary = summary_of(&log);
        let entry = summary.entries.iter().position(|r| r.len() == 10).unwrap() + 1;

        let filtered = Request { entry, contains: Some("HOST=10.0.0.1".into()), ..Default::default() };
        let page = page(&log, &summary, &filtered).unwrap();
        assert!(page.text.contains("5 lines contain \"HOST=10.0.0.1\""), "{}", page.text);
        assert!(!page.text.contains("10.0.0.0"), "{}", page.text);

        let last = page_after(&log, &summary, entry, 8);
        assert!(last.contains("showing 9–10") && !last.contains("more:"), "{last}");
        assert!(page_after(&log, &summary, entry, 50).contains("past the last line"));
    }

    fn page_after(log: &str, summary: &Summary, entry: usize, offset: usize) -> String {
        page(log, summary, &Request { entry, offset, ..Default::default() }).unwrap().text
    }

    #[test]
    fn stack_traces_come_with_their_error() {
        let log = "\
2026-11-18 10:00:01 INFO started
2026-11-18 10:00:02 ERROR request failed
java.lang.IllegalStateException: no customer
\tat com.example.Orders.load(Orders.java:42)
2026-11-18 10:00:03 INFO done";
        let summary = summary_of(log);
        let entry = entry_with(&summary, "ERROR");
        let text = page(log, &summary, &Request { entry, ..Default::default() }).unwrap().text;
        assert!(text.contains("3 lines"), "{text}");
        assert!(text.contains("Orders.java:42") && !text.contains("started"), "{text}");
    }

    #[test]
    fn bad_requests_are_explained() {
        let log = outage();
        let summary = summary_of(&log);
        let missing = page(&log, &summary, &Request { entry: 99, ..Default::default() }).err().unwrap();
        assert!(missing.contains("entries 1 to"), "{missing}");
        assert!(page(&log, &summary, &Request { entry: 0, ..Default::default() }).is_err());
        let long = Request { entry: 1, contains: Some("x".repeat(201)), ..Default::default() };
        assert!(page(&log, &summary, &long).is_err());

        let tiny = compress("one line", &Options { entry_ids: true, ..Options::default() });
        assert!(page("one line", &tiny, &Request { entry: 1, ..Default::default() }).is_err());
    }

    #[test]
    fn pages_are_bounded_and_checked_again() {
        let mut log = String::new();
        for i in 0..150 {
            log.push_str(&format!("2026-11-18T10:00:00Z ERROR upload {i} failed {}\n", "x".repeat(3_000)));
        }
        let summary = summary_of(&log);
        let biggest = (0..summary.entries.len()).max_by_key(|&i| summary.entries[i].len()).unwrap() + 1;
        let request = Request { entry: biggest, limit: Some(500), ..Default::default() };
        let text = page(&log, &summary, &request).unwrap().text;
        assert!(text.chars().count() < MAX_PAGE_CHARS + 500, "{}", text.len());
        assert!(text.contains("more characters]") && text.contains("more: ask again"));

        let secret = "2026-11-18T10:00:00Z ERROR login failed token=abc\n".repeat(3);
        let summary = summary_of(&secret);
        let shown = page(&secret, &summary, &Request { entry: 1, ..Default::default() }).unwrap();
        assert!(!shown.text.contains("token=abc"), "{}", shown.text);
        assert!(shown.privacy.secrets > 0);
    }
}
