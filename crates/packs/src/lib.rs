//! # takeforge-packs
//!
//! Product knowledge as data (ADR-0004). A pack (`packs/<id>/`) holds the rules, schemas and
//! word lists for one content type. This crate loads packs and checks what a model wrote with them.
//! The full clip prompts are built by the media worker (`shorts/brief.py`, ADR-0015).
//!
//! **Owns:** pack parsing/validation, the lint, the casting rules, the topic log.
//! **Never:** calls a model or hard-codes a rule that belongs in a pack file.

pub mod cast_form;
pub mod casting;
pub mod lint;
pub mod pack;
pub mod scenario;
pub mod topics;

pub use casting::{CastRow, Casting, CastingError, Uncovered};
pub use lint::{Finding, Lint, LintError, Severity};
pub use pack::{Language, Limits, Look, Pack, PackError};
