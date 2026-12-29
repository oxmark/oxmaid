//! Renders a Mermaid file (or stdin) to SVG on stdout, or as text with `--text`
//! (`--ascii` for plain ASCII).
//!
//! ```sh
//! cargo run --example render -- examples/diagrams/basic.mmd > basic.svg
//! cargo run --example render -- --text examples/diagrams/basic.mmd
//! ```
use std::io::Read;

use oxmaid::{RenderOptions, TextCharset, TextOptions};

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let charset = match args.peek().map(String::as_str) {
        Some("--text") => Some(TextCharset::Unicode),
        Some("--ascii") => Some(TextCharset::Ascii),
        _ => None,
    };
    let path = if charset.is_some() {
        args.nth(1)
    } else {
        args.next()
    };
    let src = match path {
        Some(path) => std::fs::read_to_string(&path).unwrap_or_else(|e| {
            eprintln!("cannot read {path}: {e}");
            std::process::exit(2);
        }),
        None => {
            let mut s = String::new();
            std::io::stdin()
                .read_to_string(&mut s)
                .expect("cannot read stdin");
            s
        }
    };
    let drawn = match charset {
        Some(_) => {
            let text = TextOptions {
                charset,
                ..TextOptions::default()
            };
            oxmaid::render_text_with(&src, &text, &RenderOptions::default())
        }
        None => oxmaid::render(&src),
    };
    match drawn {
        Ok(drawn) => println!("{drawn}"),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
