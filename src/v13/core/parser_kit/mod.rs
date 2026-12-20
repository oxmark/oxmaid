//! `core/src/parser-kit`: the pieces of the parser kit the jison-family lexers share (the
//! character classes on code points, the v12 source view and `cook`, and the AST ids).
//!
//! Lexers here read UTF-8 bytes where TypeScript reads UTF-16 code units: every class test is on
//! ASCII bytes, and a character outside ASCII is decoded where a rule asks about it
//! ([`chars::cp_at`]), so a scan never stops inside a character.

pub(crate) mod ast_ids;
pub(crate) mod chars;
#[rustfmt::skip]
pub(crate) mod letters;
pub(crate) mod source_view;
