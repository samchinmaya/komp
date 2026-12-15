//! Throw thousands of random and malformed inputs at the privacy check and the
//! compressor and check that they never panic, always give the same answer for
//! the same input, and never produce more than a bounded amount of text.
//!
//! The inputs come from a small seeded generator, so a failure prints the seed
//! and case that reproduce it. Deeper, coverage-guided fuzzing lives in `fuzz/`.

use komp::compress::{Options, compress};
use komp::guard;

/// xorshift64*: tiny, deterministic, good enough to pick fragments.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const PREFIXES: &[&str] = &[
    "2026-11-18T10:00:01.123Z ",
    "2026-11-18 10:00:01,123 ",
    "Nov 18 10:00:01 host app[12]: ",
    "I1118 10:00:01.123456    2345 kubelet.go:2123] ",
    "081109 203615 148 ",
    "03-17 16:13:38.811  1702  2395 D ",
    "[Sun Dec 04 04:47:44 2005] ",
    "20171223-22:15:29:606|",
    "- 1117838570 2005.06.03 R02-M1 2005-06-03-15.42.50.675872 R02-M1 RAS KERNEL ",
    "[pod/api-7d9f] ",
    "api-1  | ",
    "2026-11-18T10:00:01.1Z stdout F ",
    "127.0.0.1 - - [18/Nov/2026:10:00:01 +0000] \"GET / HTTP/1.1\" 200 12 ",
    "",
    "    ",
    "\t",
    "\x1b[31m",
];
const LEVELS: &[&str] =
    &["INFO ", "WARN ", "ERROR ", "FATAL ", "[error] ", "level=error ", "DEBUG: ", "", "E ", "TRACE"];
const BODIES: &[&str] = &[
    "GET /health 200 2ms",
    "db connection refused: 10.0.3.17:5432",
    "retrying in 4s (attempt 3/5)",
    "user alice logged in",
    "java.lang.NullPointerException: x is null",
    "    at com.shop.Orders.get(Orders.java:57)",
    "Caused by: java.io.IOException",
    "... 12 more",
    "Traceback (most recent call last):",
    "  File \"app.py\", line 3, in <module>",
    "ZeroDivisionError: division by zero",
    "{\"level\":\"error\",\"msg\":\"boom\",\"err\":{\"stack\":\"Error: boom\\n    at x (a.js:1:1)\"}}",
    "{\"level\":50,\"time\":1795000000000,\"msg\":\"ok\"}",
    "{\"log\":\"hello\\n\",\"stream\":\"stdout\",\"time\":\"2026-11-18T10:00:01Z\"}",
    "{not json",
    "{}",
    "[]",
    "password=hunter2 token=abc123def456",
    "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJl",
    "-----BEGIN RSA PRIVATE KEY-----",
    "postgres://admin:s3cret@db:5432/app",
    "card 4111 1111 1111 1111 email a@b.co",
    "status={200|503} ×4 → ␁",
    "Ünïcödé ✓ 日本語 🚀 العربية",
    "\u{0}\u{7}\u{1b}\u{7f}",
    "a b c d e f g h i j k l m n o p q r s t u v w x y z",
    "─────────────────────",
    "=",
    ":",
    "|||",
    "[[[[[[[[",
    "}}}}}}}}",
    "\"\"\"\"",
    "\\\\\\",
    "%s %d %n",
];

fn random_text(rng: &mut Rng) -> String {
    let lines = rng.below(60);
    let mut out = String::new();
    for _ in 0..lines {
        match rng.below(20) {
            // occasionally raw random characters, including multi-byte ones
            0 => {
                for _ in 0..rng.below(200) {
                    let c = char::from_u32((rng.next() % 0x3000) as u32).unwrap_or('?');
                    out.push(c);
                }
            }
            // occasionally one very long line
            1 => out.push_str(&rng.pick(BODIES).repeat(1 + rng.below(100))),
            _ => {
                out.push_str(rng.pick(PREFIXES));
                out.push_str(rng.pick(LEVELS));
                out.push_str(rng.pick(BODIES));
                if rng.below(3) == 0 {
                    out.push_str(&format!(" id={} n={}", rng.next(), rng.below(1000)));
                }
            }
        }
        out.push_str(if rng.below(10) == 0 { "\r\n" } else { "\n" });
    }
    out
}

fn options() -> Options {
    Options::default()
}

#[test]
fn random_inputs_never_panic_and_stay_bounded() {
    for seed in 1..=3_000u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let input = random_text(&mut rng);
        let summary = compress(&input, &options());
        let chars = summary.text.chars().count();
        assert!(
            chars <= input.chars().count().max(40_000),
            "seed {seed}: {chars} chars out for {} in",
            input.chars().count()
        );
        let again = compress(&input, &options());
        assert_eq!(summary.text, again.text, "seed {seed}: not deterministic");

        // The privacy check must never panic either, and what it lets through
        // must survive compression.
        if let Ok(checked) = guard::check(&input, true) {
            let _ = compress(&checked.text, &options());
        }
        let _ = guard::check(&input, false);
    }
}

#[test]
fn redaction_is_stable_when_applied_twice() {
    for seed in 1..=1_000u64 {
        let mut rng = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
        let input = random_text(&mut rng);
        let once = guard::redact(&input).text;
        let twice = guard::redact(&once);
        assert_eq!(once, twice.text, "seed {seed}: redacting twice changed the text");
        assert_eq!(twice.report.secrets + twice.report.personal, 0, "seed {seed}: markers were redacted again");
    }
}

#[test]
fn pathological_shapes() {
    let cases: Vec<(&str, String)> = vec![
        ("empty", String::new()),
        ("only newlines", "\n".repeat(100_000)),
        ("only spaces", " ".repeat(100_000)),
        ("one 5 MB line", "x".repeat(5_000_000)),
        ("one 1 MB line of words", "word ".repeat(200_000)),
        ("50,000 unique lines", (0..50_000).map(|i| format!("ERROR unique-{i} {}\n", i * 7919)).collect()),
        ("50,000 identical lines", "2026-11-18T10:00:01Z INFO same\n".repeat(50_000)),
        (
            "5,000 distinct templates",
            (0..5_000).map(|i| format!("WARN {}\n", "w ".repeat(i % 97) + &i.to_string())).collect(),
        ),
        ("deep JSON", format!("{}{}\n", "{\"a\":".repeat(5_000), "}".repeat(5_000))),
        ("huge stack trace", format!("ERROR boom\n{}", "    at x.y(Z.java:1)\n".repeat(50_000))),
        ("NUL bytes", "\0".repeat(10_000)),
        ("mixed line endings", "a\rb\r\nc\n".repeat(10_000)),
    ];
    for (name, input) in cases {
        let summary = compress(&input, &options());
        assert!(
            summary.text.chars().count() <= input.chars().count().max(40_000),
            "{name}: output too large ({} chars)",
            summary.text.chars().count()
        );
        let _ = guard::check(&input, true);
    }
}
