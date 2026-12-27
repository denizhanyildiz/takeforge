//! # takeforge-packs
//!
//! Product knowledge as data (ADR-0004). A pack (`packs/<id>/`) holds the rules, schemas, risk
//! guards and recipe for one content type. This crate loads packs and runs the deterministic
//! expanders that turn compact LLM output into full prompts — so the model never spends tokens
//! writing text that code can add.
//!
//! **Owns:** pack parsing/validation, guard matching, prompt expansion.
//! **Never:** calls a model or hard-codes a rule that belongs in a pack file.

pub mod cast_form;
pub mod casting;
pub mod expand;
pub mod guards;
pub mod lint;
pub mod pack;
pub mod scenario;
pub mod topics;

pub use casting::{CastRow, Casting, CastingError, Uncovered};
pub use expand::{Channel, Clip, ExpandError, Expander};
pub use guards::{GuardCatalog, GuardError, RiskGuard};
pub use lint::{Finding, Lint, LintError, Severity};
pub use pack::{Language, Limits, Look, Pack, PackError};
