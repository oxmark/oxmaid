//! Renders arbitrary sources as Mermaid 12 and Mermaid 13, with the default
//! limits: no panic, and no input slower than libFuzzer's `-timeout`.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let _ = oxmaid::render(src);
        let _ = oxmaid::render_with(src, &oxmaid::RenderOptions::mermaid13());
    }
});
