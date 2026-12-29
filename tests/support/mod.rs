//! Rendering like Mermaid 12, which is not the default.

use oxmaid::{render_with, RenderOptions, Result};

/// `oxmaid::render` with the Mermaid 12 renderer.
pub fn render(src: &str) -> Result<String> {
    render_with(src, &RenderOptions::mermaid12())
}
