//! Per-run token budgets (ARCHITECTURE §6, rule 8).
//!
//! A recipe run gets a budget; every provider call charges its [`Usage`] before the next step
//! starts. Exceeding it stops the run with a clear error instead of silently spending more.

use takeforge_providers::Usage;
use thiserror::Error;

/// Returned when a charge would push a run past its budget.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("token budget exceeded: limit {limit}, would reach {attempted}")]
pub struct BudgetExceeded {
    /// Configured limit.
    pub limit: u64,
    /// Total the charge would have produced.
    pub attempted: u64,
}

/// Running total against a fixed limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenBudget {
    limit: u64,
    spent: u64,
}

impl TokenBudget {
    /// New budget with `limit` tokens.
    pub fn new(limit: u64) -> Self {
        Self { limit, spent: 0 }
    }

    /// A budget that already has `spent` tokens used (a resumed run).
    pub fn with_spent(limit: u64, spent: u64) -> Self {
        Self { limit, spent }
    }

    /// Record a call's usage. The usage is still recorded when it exceeds the limit (the tokens
    /// were spent), and the error tells the caller to stop.
    pub fn charge(&mut self, usage: Usage) -> Result<(), BudgetExceeded> {
        self.spent = self.spent.saturating_add(usage.total());
        if self.spent > self.limit {
            return Err(BudgetExceeded {
                limit: self.limit,
                attempted: self.spent,
            });
        }
        Ok(())
    }

    /// Tokens spent so far.
    pub fn spent(&self) -> u64 {
        self.spent
    }

    /// Tokens left before the limit.
    pub fn remaining(&self) -> u64 {
        self.limit.saturating_sub(self.spent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(n: u32) -> Usage {
        Usage {
            input_tokens: n,
            ..Usage::default()
        }
    }

    #[test]
    fn charges_until_limit_then_errors() {
        let mut b = TokenBudget::new(100);
        assert!(b.charge(usage(60)).is_ok());
        assert_eq!(b.remaining(), 40);
        assert_eq!(
            b.charge(usage(50)),
            Err(BudgetExceeded {
                limit: 100,
                attempted: 110
            })
        );
        assert_eq!(b.spent(), 110);
        assert_eq!(b.remaining(), 0);
    }
}
