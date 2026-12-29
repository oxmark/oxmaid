# Repository Guidelines

## Project Structure

Oxmaid is a dependency-free Rust library that renders Mermaid diagrams as SVG or text, like Mermaid 13.0.0 by default (`src/v13/`, see its README) and like Mermaid 12.4.1 with `RenderOptions::mermaid12()` (the `mermaid12` Cargo feature, on by default). The public API (`detect`, `parse`, `render`, `render_text`, and their `_with` forms) lives in `src/lib.rs`. In the Mermaid 12 renderer, each diagram type has a model, parser, and renderer in `src/flowchart/`, `src/sequence/`, or `src/class/`. Embedded stylesheets and SVG assets live alongside their renderers. Shared layout, text metrics, configuration, and SVG helpers live directly under `src/`.

Integration tests live in `tests/`, Mermaid reference data in `tests/fixtures/`, and fixture generators in `tools/conformance/`. The example renderer is `examples/render.rs`, with sample inputs in `examples/diagrams/`.

## Build, Test, and Run

Run these commands from the repository root. CI uses stable Rust and runs the format, lint, and test checks below.

- `cargo build` compiles the library.
- `cargo fmt --check` verifies formatting. Run `cargo fmt` to apply it.
- `cargo clippy --all-targets -- -D warnings` lints every target and treats warnings as errors.
- `cargo test` runs the Rust test suite. `cargo test --no-default-features` runs it without the Mermaid 12 renderer.
- `cargo +nightly fuzz run render -O fuzz/corpus/render fuzz/seeds/render -- -timeout=10 -max_len=4096` fuzzes `oxmaid::render` (install with `cargo install cargo-fuzz`). A weekly workflow runs it too; a slow input is a bug, like a crash.
- `cargo run --example render -- examples/diagrams/basic.mmd > basic.svg` renders a sample flowchart.

## Coding Style

Use Rust 2021 and keep changes compatible with the declared minimum Rust version, 1.82 (checked in CI). Follow rustfmt’s four-space indentation, use `snake_case` for modules and functions, and use `PascalCase` for types. Regenerate `src/class/tables.rs` with `tools/jison/gen.py` when updating the upstream parser tables.

## Testing

Use Rust’s built-in `#[test]` framework and name tests for the behavior they cover, such as `class_parser_matches_mermaid`. Put public API regressions in the relevant integration suite. Run a focused suite with `cargo test --test sequence_svg`. When updating reference data, use the Mermaid 12.4.1 oracle tooling described in `tools/conformance/README.md` and the diagram-specific scripts under `tools/conformance/`. `tests/svg_conformance.rs` checks rendered SVGs byte for byte against Mermaid's e2e corpus: a case marked `ok` must keep matching (`tests/svg13_conformance.rs` does the same for Mermaid 13, and `tests/text13_conformance.rs` for its text output, with `OXMAID_TEXT_RESTATUS=1`), and after a renderer change run `OXMAID_SVG_RESTATUS=1 cargo test --test svg_conformance` to record the cases that now match.

## Commits and Pull Requests

Use Conventional Commits, such as `feat(class): port class diagrams from Mermaid 12.3` or `fix: drop CSS expression() values from diagram styles`. Release Please uses these messages to generate releases and changelogs. In pull requests, explain the behavior change, list the checks you ran, and link the related issue when available. Include before-and-after SVG previews for visible rendering changes.
