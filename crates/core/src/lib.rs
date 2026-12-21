//! # takeforge-core
//!
//! Orchestration: recipes (typed step graphs), the heavy-job scheduler and token budgets.
//!
//! **Owns:** run lifecycle, step ordering, resource arbitration, budget enforcement.
//! **Never:** contains provider wire formats (see `takeforge-providers`) or UI code.

pub mod budget;
pub mod metered;
pub mod scheduler;

pub use budget::{BudgetExceeded, TokenBudget};
pub use metered::{Metered, StepError};
pub use scheduler::{HeavyJobGuard, HeavyJobKind, HeavyJobLock};
