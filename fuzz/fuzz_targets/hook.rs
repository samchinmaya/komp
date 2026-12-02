//! The UserPromptSubmit hook reads JSON from Claude Code and must never panic on it.
#![no_main]

use komp::guard;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = guard::prompt_hook(&String::from_utf8_lossy(data));
});
