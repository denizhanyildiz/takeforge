//! Heavy-job arbitration.
//!
//! On a 16 GB machine a local LLM, Whisper, Kokoro and a video model cannot share memory.
//! [`HeavyJobLock`] guarantees that at most one heavy job runs at a time (PERFORMANCE.md rule 2).
//! It is a single-permit semaphore: waiting costs nothing, and the permit is released when the
//! [`HeavyJobGuard`] is dropped — including on error or panic unwinding — so it cannot leak.

use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Kinds of work that need the machine's memory to themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeavyJobKind {
    /// Local LLM inference.
    LocalLlm,
    /// Speech-to-text (Whisper).
    SpeechToText,
    /// Text-to-speech (Kokoro).
    TextToSpeech,
    /// FFmpeg assembly / encoding.
    MediaAssembly,
    /// Local video generation.
    VideoGeneration,
    /// Downloading and installing an app update (ends in a restart).
    AppUpdate,
}

/// Process-wide lock that serialises heavy jobs. Cheap to clone (shares one semaphore).
#[derive(Debug, Clone)]
pub struct HeavyJobLock {
    permits: Arc<Semaphore>,
}

impl Default for HeavyJobLock {
    fn default() -> Self {
        Self::new()
    }
}

impl HeavyJobLock {
    /// Create a lock with a single permit.
    pub fn new() -> Self {
        Self {
            permits: Arc::new(Semaphore::new(1)),
        }
    }

    /// Wait until no other heavy job is running, then hold the permit until the guard drops.
    pub async fn acquire(&self, kind: HeavyJobKind) -> HeavyJobGuard {
        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .expect("the heavy-job semaphore is never closed");
        HeavyJobGuard {
            _permit: permit,
            kind,
        }
    }

    /// Take the permit only if it is free right now.
    pub fn try_acquire(&self, kind: HeavyJobKind) -> Option<HeavyJobGuard> {
        Arc::clone(&self.permits)
            .try_acquire_owned()
            .ok()
            .map(|permit| HeavyJobGuard {
                _permit: permit,
                kind,
            })
    }

    /// Whether a heavy job is currently running.
    pub fn is_busy(&self) -> bool {
        self.permits.available_permits() == 0
    }
}

/// Proof that the caller holds the heavy-job permit. Dropping it releases the permit.
#[derive(Debug)]
pub struct HeavyJobGuard {
    _permit: OwnedSemaphorePermit,
    kind: HeavyJobKind,
}

impl HeavyJobGuard {
    /// Which job holds the permit.
    pub fn kind(&self) -> HeavyJobKind {
        self.kind
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_one_heavy_job_at_a_time() {
        let lock = HeavyJobLock::new();
        let guard = lock.acquire(HeavyJobKind::TextToSpeech).await;
        assert!(lock.is_busy());
        assert!(lock.try_acquire(HeavyJobKind::SpeechToText).is_none());
        drop(guard);
        assert!(!lock.is_busy());
        assert!(lock.try_acquire(HeavyJobKind::SpeechToText).is_some());
    }
}
