//! Open/migrate, cache caps, ledger totals and run resume against real SQLite files.

use takeforge_store::{CacheCaps, CacheEntry, LedgerRow, RunRecord, StepRecord, Store, StoreError};

fn entry(text: &str) -> CacheEntry {
    CacheEntry {
        step_id: "draft".into(),
        model: "m".into(),
        response: text.into(),
        tokens_in: 10,
        tokens_out: 5,
    }
}

fn row(run: &str, input: u32, hit: bool) -> LedgerRow {
    LedgerRow {
        run_id: run.into(),
        step_id: "draft".into(),
        provider: "local:ollama".into(),
        model: "m".into(),
        input_tokens: input,
        cached_input_tokens: 0,
        output_tokens: 3,
        cost_micro_usd: Some(100),
        cache_hit: hit,
        job: "v1".into(),
        duration_ms: (!hit).then_some(40),
    }
}

#[tokio::test]
async fn fresh_database_opens_and_data_survives_reopen() {
    let dir = tempdir("fresh");
    let path = dir.join("nested/takeforge.db");
    let caps = CacheCaps::default();
    {
        let s = Store::open(&path, caps).await.expect("open");
        s.cache_put("k", entry("hello"), caps).await.expect("put");
    }
    let s = Store::open(&path, caps).await.expect("reopen");
    let hit = s.cache_get("k").await.expect("get").expect("hit");
    assert_eq!(hit.response, "hello");
    assert!(s.cache_get("missing").await.expect("get").is_none());
}

#[tokio::test]
async fn old_database_is_migrated_and_newer_one_is_refused_untouched() {
    let dir = tempdir("versions");
    let caps = CacheCaps::default();

    // A database at version 0 (no tables) is migrated.
    let old = dir.join("old.db");
    rusqlite::Connection::open(&old).expect("create");
    Store::open(&old, caps).await.expect("migrate old");

    // A database from the future is refused and its version stays.
    let newer = dir.join("newer.db");
    {
        let c = rusqlite::Connection::open(&newer).expect("create");
        c.pragma_update(None, "user_version", 99)
            .expect("set version");
    }
    let err = Store::open(&newer, caps).await.err().expect("refused");
    assert!(
        matches!(err, StoreError::NewerDatabase { found: 99, .. }),
        "{err}"
    );
    let c = rusqlite::Connection::open(&newer).expect("reopen");
    let v: u32 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .expect("version");
    assert_eq!(v, 99);
    let tables: u32 = c
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
            [],
            |r| r.get(0),
        )
        .expect("count");
    assert_eq!(tables, 0, "a newer database must not be altered");
}

#[tokio::test]
async fn size_cap_evicts_least_recently_used() {
    let s = Store::open_in_memory().await.expect("open");
    let caps = CacheCaps {
        max_bytes: 10,
        max_age_secs: 1_000_000,
    };
    s.cache_put("a", entry("12345"), caps).await.expect("a");
    s.cache_put("b", entry("12345"), caps).await.expect("b");
    s.cache_put("c", entry("12345"), caps).await.expect("c");
    assert!(s.cache_bytes().await.expect("bytes") <= 10);
    assert!(s.cache_get("c").await.expect("c").is_some(), "newest stays");
    assert!(s.cache_get("a").await.expect("a").is_none(), "oldest goes");
}

#[tokio::test]
async fn age_cap_drops_unused_entries() {
    let s = Store::open_in_memory().await.expect("open");
    let keep = CacheCaps::default();
    s.cache_put("a", entry("x"), keep).await.expect("put");
    // A negative max age makes everything "too old".
    s.maintain(CacheCaps {
        max_bytes: u64::MAX,
        max_age_secs: -10,
    })
    .await
    .expect("maintain");
    assert!(s.cache_get("a").await.expect("get").is_none());
}

#[tokio::test]
async fn ledger_sums_per_run() {
    let s = Store::open_in_memory().await.expect("open");
    s.ledger_record(row("r1", 100, false)).await.expect("1");
    s.ledger_record(row("r1", 0, true)).await.expect("2");
    s.ledger_record(row("r2", 7, false)).await.expect("3");
    let t = s.ledger_totals("r1").await.expect("totals");
    assert_eq!((t.input_tokens, t.output_tokens), (100, 6));
    assert_eq!((t.cost_micro_usd, t.cache_hits), (200, 1));
    assert_eq!(
        s.ledger_totals("none").await.expect("empty").input_tokens,
        0
    );
}

#[tokio::test]
async fn failed_run_keeps_finished_steps_for_resume() {
    let s = Store::open_in_memory().await.expect("open");
    s.run_start(RunRecord {
        run_id: "r".into(),
        project: "p".into(),
        topic: "t".into(),
        status: "running".into(),
    })
    .await
    .expect("start");
    s.step_save(
        "r",
        StepRecord {
            step_id: "draft".into(),
            input_hash: "h1".into(),
            output: Some("{}".into()),
            status: "done".into(),
            error: None,
        },
    )
    .await
    .expect("draft");
    s.step_save(
        "r",
        StepRecord {
            step_id: "verify".into(),
            input_hash: "h2".into(),
            output: None,
            status: "failed".into(),
            error: Some("budget".into()),
        },
    )
    .await
    .expect("verify");
    s.run_finish("r", "failed").await.expect("finish");

    let steps = s.steps("r").await.expect("steps");
    let resume_at = steps.iter().find(|st| st.output.is_none()).expect("gap");
    assert_eq!(resume_at.step_id, "verify");
    assert_eq!(
        s.run_get("r").await.expect("run").expect("some").status,
        "failed"
    );
}

fn tempdir(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tf-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).expect("mkdir");
    p
}

#[tokio::test]
async fn ledger_counts_per_video_and_calls_before_it_can_be_claimed() {
    let s = Store::open_in_memory().await.expect("open");
    s.ledger_record(row("v1-1", 100, false)).await.expect("1");
    s.ledger_record(row("v1-2", 0, true)).await.expect("2");
    let idea = LedgerRow {
        job: String::new(),
        step_id: "ideas".into(),
        ..row("call:ideas", 7, false)
    };
    s.ledger_record(idea.clone()).await.expect("3");
    let steps = s.ledger_by_step("v1").await.expect("v1");
    assert_eq!(steps.len(), 1);
    let draft = &steps[0];
    assert_eq!((draft.tokens, draft.calls, draft.duration_ms), (106, 1, 40));
    s.ledger_claim("call:ideas", "v1").await.expect("claim");
    // The next video does not get them again.
    s.ledger_claim("call:ideas", "v2").await.expect("claim");
    assert_eq!(s.ledger_by_step("v1").await.expect("v1").len(), 2);
    assert!(s.ledger_by_step("v2").await.expect("v2").is_empty());
    // Single calls are not runs.
    assert_eq!(s.ledger_recent_runs(5).await.expect("runs").len(), 2);
}

#[tokio::test]
async fn ledger_by_day_keeps_videos_and_steps_apart() {
    let s = Store::open_in_memory().await.expect("open");
    s.ledger_record(row("v1-1", 100, false)).await.expect("1");
    s.ledger_record(row("v1-2", 100, false)).await.expect("2");
    let chat = LedgerRow {
        job: String::new(),
        step_id: "chat".into(),
        ..row("call:chat", 7, false)
    };
    s.ledger_record(chat).await.expect("3");
    let days = s.ledger_by_day().await.expect("days");
    let shown: Vec<_> = days
        .iter()
        .map(|d| (d.job.as_str(), d.step.tokens, d.step.calls, d.day.len()))
        .collect();
    assert_eq!(shown, [("", 10, 1, 10), ("v1", 206, 2, 10)]);
}

#[tokio::test]
async fn ledger_meter_per_provider_and_recent_runs() {
    let s = Store::open_in_memory().await.expect("open");
    s.ledger_record(row("r1", 100, false)).await.expect("1");
    s.ledger_record(row("r1", 0, true)).await.expect("2");
    s.ledger_record(row("r2", 7, false)).await.expect("3");
    let p = s.ledger_by_provider().await.expect("by provider");
    assert_eq!(p.len(), 1);
    assert_eq!(
        (p[0].tokens, p[0].calls, p[0].cost_micro_usd),
        (116, 2, 300)
    );
    let r = s.ledger_recent_runs(5).await.expect("runs");
    assert_eq!(
        r.iter().map(|x| x.run_id.as_str()).collect::<Vec<_>>(),
        ["r2", "r1"]
    );
    assert_eq!((r[1].tokens, r[1].cache_hits), (106, 1));
    assert_eq!(s.ledger_recent_runs(1).await.expect("one").len(), 1);
}

#[tokio::test]
async fn only_the_newest_unfinished_run_with_the_step_is_resumed() {
    let store = Store::open_in_memory().await.expect("open");
    let start = |id: &str| {
        store.run_start(RunRecord {
            run_id: id.into(),
            project: "p".into(),
            topic: "t".into(),
            status: "running".into(),
        })
    };
    let step = |id: &str| StepRecord {
        step_id: id.into(),
        input_hash: "h".into(),
        output: Some("{}".into()),
        status: "done".into(),
        error: None,
    };
    let resume = || store.run_to_resume("a_b", "draft");

    start("a_b-100").await.expect("start");
    assert_eq!(resume().await.expect("read"), None, "no draft yet");
    store
        .step_save("a_b-100", step("draft"))
        .await
        .expect("save");
    assert_eq!(resume().await.expect("read").as_deref(), Some("a_b-100"));
    store.run_finish("a_b-100", "failed").await.expect("finish");
    assert_eq!(resume().await.expect("read").as_deref(), Some("a_b-100"));

    // A run of the video `a_b-2` is not a run of `a_b`.
    start("a_b-2-200").await.expect("start");
    assert_eq!(resume().await.expect("read").as_deref(), Some("a_b-100"));

    start("a_b-300").await.expect("start");
    store
        .step_save("a_b-300", step("draft"))
        .await
        .expect("save");
    for (status, open) in [("rejected", false), ("done", false), ("failed", true)] {
        store.run_finish("a_b-300", status).await.expect("finish");
        assert_eq!(resume().await.expect("read").is_some(), open, "{status}");
    }

    // What a run left stays known after a scenario took its place, and while a newer run has no
    // draft yet; a run that ended with an answer left nothing.
    let left = || store.left_replies("a_b", "draft");
    for (status, kept) in [("done", false), ("rejected", false), ("replaced", true)] {
        store.run_finish("a_b-300", status).await.expect("finish");
        assert_eq!(left().await.expect("read"), kept, "{status}");
    }
    start("a_b-400").await.expect("start");
    assert_eq!(resume().await.expect("read"), None);
    assert!(left().await.expect("read"));
}
