//! The compressor must never panic, and its output stays bounded.
#![no_main]

use komp::compress::{Options, compress};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let summary = compress(&text, &Options::default());
    assert!(summary.text.chars().count() <= text.chars().count().max(40_000));
});
