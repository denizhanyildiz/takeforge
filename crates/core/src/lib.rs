//! # takeforge-core
//!
//! Orchestration: recipes (typed step graphs), the heavy-job scheduler and token budgets.
//!
//! **Owns:** run lifecycle, step ordering, resource arbitration, budget enforcement.
//! **Never:** contains provider wire formats (see `takeforge-providers`) or UI code.

pub mod budget;
pub mod engine;
pub mod metered;
pub mod project;
pub mod scheduler;

pub use budget::{BudgetExceeded, TokenBudget};
pub use engine::{EngineError, ProviderSet, RunRequest, TextEngine, Written};
pub use metered::{Metered, StepError};
pub use project::{Price, Pricing, Project, ProjectError, ReviewPolicy, Role, Route};
pub use scheduler::{HeavyJobGuard, HeavyJobKind, HeavyJobLock};
