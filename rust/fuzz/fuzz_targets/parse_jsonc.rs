#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        // The parser must never panic on a config file, whatever is in it.
        let _ = scm::jsonc::parse_jsonc(text);
    }
});
