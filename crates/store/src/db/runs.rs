//! Run records (ADR-0011 §1): what each step of a run stored, so a failed run can resume at the
//! first step without an output.

use rusqlite::{params, OptionalExtension};

use super::{now_secs, Store, StoreError};

/// A run of the text steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    /// Unique id.
    pub run_id: String,
    /// Project (channel) name.
    pub project: String,
    /// Topic being written.
    pub topic: String,
    /// `running` (also when it was stopped or cut off), `done`, `failed` (may go on) or `rejected`
    /// (ended for good: its scenario stayed wrong).
    pub status: String,
}

/// What one step of a run stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRecord {
    /// Step id.
    pub step_id: String,
    /// Hash of the step's inputs (a changed input invalidates the stored output).
    pub input_hash: String,
    /// The step's output, once it succeeded.
    pub output: Option<String>,
    /// `done` or `failed`.
    pub status: String,
    /// Plain-language error for a failed step.
    pub error: Option<String>,
}

impl Store {
    /// Create a run, or reset its status if it exists.
    pub async fn run_start(&self, run: RunRecord) -> Result<(), StoreError> {
        let now = now_secs();
        self.run(move |c| {
            c.execute(
                "INSERT INTO runs (run_id, project, topic, status, started_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(run_id) DO UPDATE SET status = excluded.status, finished_at = NULL",
                params![run.run_id, run.project, run.topic, run.status, now],
            )?;
            Ok(())
        })
        .await
    }

    /// Set a run's status; a final status also stamps the finish time.
    pub async fn run_finish(&self, run_id: &str, status: &str) -> Result<(), StoreError> {
        let (run_id, status) = (run_id.to_owned(), status.to_owned());
        let now = now_secs();
        self.run(move |c| {
            let finished = (status != "running").then_some(now);
            c.execute(
                "UPDATE runs SET status = ?2, finished_at = ?3 WHERE run_id = ?1",
                params![run_id, status, finished],
            )?;
            Ok(())
        })
        .await
    }

    /// Read a run.
    pub async fn run_get(&self, run_id: &str) -> Result<Option<RunRecord>, StoreError> {
        let run_id = run_id.to_owned();
        self.run(move |c| {
            Ok(c.query_row(
                "SELECT run_id, project, topic, status FROM runs WHERE run_id = ?1",
                [run_id],
                |r| {
                    Ok(RunRecord {
                        run_id: r.get(0)?,
                        project: r.get(1)?,
                        topic: r.get(2)?,
                        status: r.get(3)?,
                    })
                },
            )
            .optional()?)
        })
        .await
    }

    /// The newest run of `job` when it can go on: it did not end, and `step` is stored. Run ids are
    /// `<job>-<unix seconds>`; an older run is never offered once a newer one ended.
    pub async fn run_to_resume(&self, job: &str, step: &str) -> Result<Option<String>, StoreError> {
        let newest = self.runs_of(job, step).await?.into_iter().next();
        Ok(newest.and_then(|(id, status, stored)| {
            (stored && matches!(status.as_str(), "running" | "failed")).then_some(id)
        }))
    }

    /// Whether the newest run of `job` that got as far as `step` ended without an answer, so its
    /// replies are still kept and a new run would be given them.
    pub async fn left_replies(&self, job: &str, step: &str) -> Result<bool, StoreError> {
        let mut runs = self.runs_of(job, step).await?.into_iter();
        let last = runs.find(|(_, _, stored)| *stored);
        Ok(last.is_some_and(|(_, status, _)| !matches!(status.as_str(), "done" | "rejected")))
    }

    /// The runs of `job`, newest first: id, status, and whether `step` is stored.
    async fn runs_of(
        &self,
        job: &str,
        step: &str,
    ) -> Result<Vec<(String, String, bool)>, StoreError> {
        let (prefix, step) = (format!("{job}-"), step.to_owned());
        self.run(move |c| {
            let mut stmt = c.prepare(
                "SELECT run_id, status, EXISTS (SELECT 1 FROM run_steps s
                    WHERE s.run_id = r.run_id AND s.step_id = ?2 AND s.status = 'done')
                 FROM runs r WHERE substr(run_id, 1, length(?1)) = ?1
                 ORDER BY started_at DESC, rowid DESC",
            )?;
            let mut rows = stmt.query(params![prefix, step])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let id: String = r.get(0)?;
                // `<job>-2` is another video, not a run of this one.
                let stamp = &id[prefix.len()..];
                if stamp.is_empty() || !stamp.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                out.push((id, r.get(1)?, r.get(2)?));
            }
            Ok(out)
        })
        .await
    }

    /// Store or replace one step's record.
    pub async fn step_save(&self, run_id: &str, step: StepRecord) -> Result<(), StoreError> {
        let run_id = run_id.to_owned();
        self.run(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO run_steps (run_id, step_id, input_hash, output, status, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    run_id,
                    step.step_id,
                    step.input_hash,
                    step.output,
                    step.status,
                    step.error
                ],
            )?;
            Ok(())
        })
        .await
    }

    /// All steps of a run, in the order they were first stored.
    pub async fn steps(&self, run_id: &str) -> Result<Vec<StepRecord>, StoreError> {
        let run_id = run_id.to_owned();
        self.run(move |c| {
            let mut stmt = c.prepare(
                "SELECT step_id, input_hash, output, status, error
                 FROM run_steps WHERE run_id = ?1 ORDER BY rowid",
            )?;
            let rows = stmt.query_map([run_id], |r| {
                Ok(StepRecord {
                    step_id: r.get(0)?,
                    input_hash: r.get(1)?,
                    output: r.get(2)?,
                    status: r.get(3)?,
                    error: r.get(4)?,
                })
            })?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
        .await
    }
}
