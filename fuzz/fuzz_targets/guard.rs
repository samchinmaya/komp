//! The privacy check must never panic, and redacting twice changes nothing.
#![no_main]

use komp::guard;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let _ = guard::check(&text, true);
    let once = guard::redact(&text).text;
    assert_eq!(guard::redact(&once).text, once);
});
