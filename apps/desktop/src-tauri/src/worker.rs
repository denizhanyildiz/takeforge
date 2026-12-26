//! Media worker supervisor.
//!
//! Starts the Python worker (`python -m takeforge_worker`) only when a request needs it, talks
//! JSON-RPC 2.0 over its stdin/stdout, and lets it exit on its own idle timeout — so no Python
//! process is resident while the user is not doing media work (PERFORMANCE.md rule 1).
//!
//! Requests are serialised: the worker is single-threaded, and the heavy-job lock in the core
//! already guarantees one heavy job at a time. Notifications (e.g. `progress`) that arrive while
//! a request is running are handed to the caller's callback. The worker's stderr (legacy logs,
//! FFmpeg output) is forwarded line by line to the log sink; nothing is buffered.
//!
//! A long call can be cancelled (`Worker::cancel`): the worker process is killed and the call
//! returns `WorkerError::Cancelled`. Every legacy step is restartable, so this is safe; the next
//! request starts a fresh worker.
//!
//! When the app quits, the worker's stdin closes; the worker sees EOF and exits on its own, so no
//! orphaned Python process is left behind.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, Notify};

/// Seconds the worker may stay idle before it exits by itself.
const IDLE_TIMEOUT_SECS: u32 = 60;

/// Methods with side effects (they create or write files, or run long media jobs). They are
/// never resent automatically: if the worker dies after reading one, it may already have acted.
const NON_IDEMPOTENT: &[&str] = &["shorts.add_clip", "shorts.prepare", "shorts.assemble"];

/// Long media steps that `Worker::cancel` may stop. Light calls are never cancelled.
const CANCELLABLE: &[&str] = &[
    "shorts.prepare",
    "shorts.clip_segments",
    "shorts.add_clip",
    "shorts.assemble",
    "shorts.voice_sample", // the first one fetches the voice model (about 330 MB)
];

/// Whether `method` may be resent after the worker exited without answering.
fn safe_to_resend(method: &str) -> bool {
    !NON_IDEMPOTENT.contains(&method) && !method.starts_with("shorts.save_")
}

/// Folders tools (CLIs, FFmpeg) are commonly installed in; a desktop app's own `PATH` is often
/// too short (an app opened from Finder gets no Homebrew folder).
pub(crate) fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".npm-global/bin"));
        if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            let mut bins: Vec<PathBuf> = versions.flatten().map(|v| v.path().join("bin")).collect();
            bins.sort();
            dirs.extend(bins.into_iter().rev());
        }
    }
    if let Some(data) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(data).join("npm"));
    }
    dirs.push("/opt/homebrew/bin".into());
    dirs.push("/usr/local/bin".into());
    dirs
}

/// The worker's `PATH`: the folder of its Python first — Takeforge's own environment keeps the
/// FFmpeg it downloaded there (TF-00118) — then the usual tool folders.
fn worker_path(python: &Path) -> std::ffi::OsString {
    let dirs = python
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .chain(search_dirs());
    // A folder name that cannot be joined (it holds the separator) falls back to the inherited PATH.
    std::env::join_paths(dirs).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

/// How to launch the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerSpec {
    /// Python interpreter (for M1: the legacy pipeline's virtual environment).
    pub python: PathBuf,
    /// Directory that contains the `takeforge_worker` package (put on `PYTHONPATH`).
    pub package_dir: PathBuf,
    /// Legacy shorts pipeline folder; enables the `shorts.*` methods.
    pub shorts_root: Option<PathBuf>,
}

/// Errors talking to the worker. Messages are shown to the user, so they are plain language.
#[derive(Debug, Error)]
pub enum WorkerError {
    /// No pipeline configured yet.
    #[error("This step needs the video folder and the media tools. Set them up in Settings → Video engine.")]
    NotConfigured,
    /// The interpreter could not be started.
    #[error("Could not start Python at {python}: {source}")]
    Spawn {
        /// Interpreter path.
        python: String,
        /// OS error.
        source: std::io::Error,
    },
    /// The worker exited while a request was running.
    #[error("The media worker stopped unexpectedly. Check the log for details.")]
    Exited,
    /// The worker reported an error (user-facing message for code -32000).
    #[error("{message}")]
    Remote {
        /// JSON-RPC error code.
        code: i64,
        /// Message from the worker.
        message: String,
    },
    /// The worker exited before answering a request that is not safe to resend automatically.
    #[error("The media worker restarted before it answered. Nothing was retried automatically; please try again.")]
    Interrupted,
    /// The user cancelled the call; the worker was stopped.
    #[error("Cancelled.")]
    Cancelled,
    /// Pipe I/O failed.
    #[error("Worker I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// The worker sent something that is not JSON-RPC.
    #[error("Invalid reply from the media worker: {0}")]
    Protocol(String),
}

/// Receives each worker stderr line.
pub type LogSink = Arc<dyn Fn(String) + Send + Sync>;

struct Running {
    child: Child,
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
}

impl Drop for Running {
    /// Stop the worker *and everything it started*. `kill_on_drop` alone ends only the Python
    /// process: an FFmpeg it launched would finish its encode on its own and, for a clip import,
    /// still replace the scene's clip after Cancel (issue #53). Only a worker that is still
    /// running is touched, so a finished one's reused process id is never hit.
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            if let Some(pid) = self.child.id() {
                kill_tree(pid);
            }
        }
    }
}

/// Kill process `pid` and its descendants with the system's own tools (no `unsafe` code).
/// Unix: the worker leads its own process group (see `spawn`), so the whole group is killed.
/// Windows: `taskkill /T` walks the tree from the worker, so it runs before the worker dies.
pub(crate) fn kill_tree(pid: u32) {
    #[cfg(unix)]
    let status = std::process::Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    #[cfg(windows)]
    let status = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status()
    };
    // `kill_on_drop` still ends the worker itself if this fails; only its children would stay.
    drop(status);
}

#[derive(Default)]
struct State {
    spec: Option<WorkerSpec>,
    running: Option<Running>,
}

/// Lazily started, self-stopping worker connection.
pub struct Worker {
    state: Mutex<State>,
    next_id: AtomicU64,
    log: LogSink,
    /// Wakes the running long call so it can stop the worker (see `cancel`).
    cancel: Notify,
    /// A cancel arrived for the current long job; consumed when that job reaches the worker
    /// (it may still be queued behind a light call). Cleared by `begin_long_job`.
    cancel_pending: AtomicBool,
    /// A long call is reading the worker's reply right now.
    long_running: AtomicBool,
    /// The app is ending: no worker is started any more (see `stop`).
    stopping: AtomicBool,
}

impl Worker {
    /// Create an unconfigured worker; nothing is started.
    pub fn new(log: LogSink) -> Self {
        Self {
            state: Mutex::new(State::default()),
            next_id: AtomicU64::new(1),
            log,
            cancel: Notify::new(),
            cancel_pending: AtomicBool::new(false),
            long_running: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
        }
    }

    /// Set (or change) how the worker is launched. A running worker is stopped so the next
    /// request uses the new settings.
    pub async fn configure(&self, spec: Option<WorkerSpec>) {
        let mut state = self.state.lock().await;
        if state.spec != spec {
            state.running = None; // dropping it stops the old process tree
            state.spec = spec;
        }
    }

    /// Call `method` and wait for its result. `on_notify(method, params)` receives notifications
    /// sent while the call runs.
    pub async fn call(
        &self,
        method: &str,
        params: Value,
        on_notify: &(dyn Fn(&str, &Value) + Send + Sync),
    ) -> Result<Value, WorkerError> {
        let mut state = self.state.lock().await;
        // Cancelled while queued behind another call: do not start it just to kill it.
        if CANCELLABLE.contains(&method) && self.cancel_pending.swap(false, Ordering::SeqCst) {
            return Err(WorkerError::Cancelled);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let line = format!(
            "{}\n",
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        );

        // The worker may have idled out since the last call: one restart is expected and fine.
        for attempt in 0..2 {
            let running = self.ensure_running(&mut state).await?;
            if running.stdin.write_all(line.as_bytes()).await.is_err()
                || running.stdin.flush().await.is_err()
            {
                state.running = None;
                if attempt == 0 {
                    continue;
                }
                return Err(WorkerError::Exited);
            }
            let mut received_any = false;
            let reply = if CANCELLABLE.contains(&method) {
                // Register for the wake-up before looking at the flag, so a cancel that lands
                // in between is never lost.
                let woken = self.cancel.notified();
                tokio::pin!(woken);
                woken.as_mut().enable();
                self.long_running.store(true, Ordering::SeqCst);
                let outcome = if self.cancel_pending.swap(false, Ordering::SeqCst) {
                    None
                } else {
                    tokio::select! {
                        reply = Self::read_reply(running, id, on_notify, &mut received_any) => Some(reply),
                        () = &mut woken => None,
                    }
                };
                self.long_running.store(false, Ordering::SeqCst);
                let Some(reply) = outcome else {
                    self.cancel_pending.store(false, Ordering::SeqCst);
                    state.running = None; // dropping it stops the process tree and its work
                    return Err(WorkerError::Cancelled);
                };
                reply
            } else {
                Self::read_reply(running, id, on_notify, &mut received_any).await
            };
            return match reply {
                Ok(value) => Ok(value),
                Err(err) => {
                    if matches!(err, WorkerError::Exited | WorkerError::Io(_)) {
                        state.running = None;
                        // EOF before any output = the worker idled out without reading our
                        // request, so it was never executed and resending is safe. Once any
                        // output arrived, the request may have had effects: never resend.
                        if attempt == 0 && !received_any {
                            if !safe_to_resend(method) {
                                // It may have been read and acted on: let the user retry.
                                return Err(WorkerError::Interrupted);
                            }
                            continue;
                        }
                    }
                    Err(err)
                }
            };
        }
        Err(WorkerError::Exited)
    }

    /// Start of a long job (prepare, clip import, assembly): forget a cancel left over from an
    /// earlier one. Call it once the heavy-job permit is held, before `call`.
    pub fn begin_long_job(&self) {
        self.cancel_pending.store(false, Ordering::SeqCst);
    }

    /// Stop the long job of this permit: if its call is reading the worker's reply, the worker
    /// is killed now; if it is still queued behind a light call, it stops as soon as it reaches
    /// the worker. Light calls are never cancelled.
    pub fn cancel(&self) {
        self.cancel_pending.store(true, Ordering::SeqCst);
        if self.long_running.load(Ordering::SeqCst) {
            self.cancel.notify_waiters();
        }
    }

    /// The app is ending: stop the worker with everything it started, also in a long job. Waits
    /// at most two seconds, for a light call that is just being answered.
    pub async fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.cancel();
        let lock = tokio::time::timeout(std::time::Duration::from_secs(2), self.state.lock());
        if let Ok(mut state) = lock.await {
            state.running = None;
        }
    }

    async fn ensure_running<'a>(
        &self,
        state: &'a mut State,
    ) -> Result<&'a mut Running, WorkerError> {
        if let Some(running) = state.running.as_mut() {
            if matches!(running.child.try_wait(), Ok(Some(_))) {
                state.running = None; // exited on idle timeout
            }
        }
        if state.running.is_none() {
            if self.stopping.load(Ordering::SeqCst) {
                return Err(WorkerError::Exited);
            }
            let spec = state.spec.as_ref().ok_or(WorkerError::NotConfigured)?;
            state.running = Some(self.spawn(spec)?);
        }
        state.running.as_mut().ok_or(WorkerError::Exited)
    }

    fn spawn(&self, spec: &WorkerSpec) -> Result<Running, WorkerError> {
        let mut cmd = Command::new(&spec.python);
        cmd.arg("-m")
            .arg("takeforge_worker")
            .arg("--idle-timeout")
            .arg(IDLE_TIMEOUT_SECS.to_string())
            .env("PYTHONPATH", &spec.package_dir)
            .env("PYTHONUNBUFFERED", "1")
            // Windows would read our UTF-8 requests in its own code page and garble a topic or a
            // folder with letters like "ı" or "ş".
            .env("PYTHONUTF8", "1")
            .env("PATH", worker_path(&spec.python))
            // Compiled files go to a temp folder, never into the installed app's own folder.
            .env(
                "PYTHONPYCACHEPREFIX",
                std::env::temp_dir().join("takeforge-pycache"),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(root) = &spec.shorts_root {
            cmd.arg("--shorts-root").arg(root);
        }
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing up
        #[cfg(unix)]
        {
            // Its own process group, so Cancel can stop FFmpeg and other children with it.
            cmd.process_group(0);
        }

        let mut child = cmd.spawn().map_err(|source| WorkerError::Spawn {
            python: spec.python.display().to_string(),
            source,
        })?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(WorkerError::Protocol("worker pipes unavailable".into()));
        };
        let log = Arc::clone(&self.log);
        // Ends by itself when the worker exits (EOF on stderr).
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                log(line);
            }
        });
        Ok(Running {
            child,
            stdin,
            stdout: BufReader::new(stdout).lines(),
        })
    }

    async fn read_reply(
        running: &mut Running,
        id: u64,
        on_notify: &(dyn Fn(&str, &Value) + Send + Sync),
        received_any: &mut bool,
    ) -> Result<Value, WorkerError> {
        loop {
            let Some(line) = running.stdout.next_line().await? else {
                return Err(WorkerError::Exited);
            };
            *received_any = true;
            let msg: Value =
                serde_json::from_str(&line).map_err(|e| WorkerError::Protocol(e.to_string()))?;
            match msg.get("id").and_then(Value::as_u64) {
                Some(reply_id) if reply_id == id => {
                    if let Some(err) = msg.get("error") {
                        return Err(WorkerError::Remote {
                            code: err.get("code").and_then(Value::as_i64).unwrap_or_default(),
                            message: err
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("unknown error")
                                .to_owned(),
                        });
                    }
                    return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
                }
                Some(_) => continue, // stale reply from an abandoned request
                None => {
                    if let Some(method) = msg.get("method").and_then(Value::as_str) {
                        on_notify(method, msg.get("params").unwrap_or(&Value::Null));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_workers_path_starts_with_its_pythons_folder() {
        let path = worker_path(Path::new("/env/bin/python"));
        let first = std::env::split_paths(&path).next();
        assert_eq!(first, Some(PathBuf::from("/env/bin")));
    }

    /// The worker package that lives in this repository.
    fn package_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../workers/media")
    }

    fn python() -> Option<PathBuf> {
        ["python3", "python"]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| {
                std::process::Command::new(p)
                    .arg("--version")
                    .output()
                    .is_ok_and(|o| o.status.success())
            })
    }

    #[test]
    fn side_effect_methods_are_never_resent() {
        for m in NON_IDEMPOTENT {
            assert!(!safe_to_resend(m), "{m}");
        }
        assert!(!safe_to_resend("shorts.save_anything_new"));
        assert!(safe_to_resend("ping"));
        assert!(safe_to_resend("shorts.check"));
    }

    #[tokio::test]
    async fn unconfigured_worker_explains_what_to_do() {
        let worker = Worker::new(Arc::new(|_| {}));
        let result = worker.call("ping", Value::Null, &|_, _| {}).await;
        assert!(matches!(result, Err(WorkerError::NotConfigured)));
    }

    #[tokio::test]
    async fn ping_round_trip_and_restart_after_exit() {
        let Some(python) = python() else { return }; // no Python on this machine: nothing to test
        let worker = Worker::new(Arc::new(|_| {}));
        worker
            .configure(Some(WorkerSpec {
                python,
                package_dir: package_dir(),
                shorts_root: None,
            }))
            .await;
        let pong = worker
            .call("ping", Value::Null, &|_, _| {})
            .await
            .expect("ping");
        assert_eq!(pong, json!("pong"));
        // Simulate an idle exit, then call again: it must be restarted transparently.
        let _ = worker.call("shutdown", Value::Null, &|_, _| {}).await;
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let pong = worker
            .call("ping", Value::Null, &|_, _| {})
            .await
            .expect("ping after restart");
        assert_eq!(pong, json!("pong"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancel_stops_a_call_that_never_answers() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("tf-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let fake = dir.join("python");
        std::fs::write(&fake, "#!/bin/sh\nsleep 30\n").expect("script");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");

        let worker = Arc::new(Worker::new(Arc::new(|_| {})));
        worker
            .configure(Some(WorkerSpec {
                python: fake,
                package_dir: dir.clone(),
                shorts_root: None,
            }))
            .await;
        let call = {
            let worker = Arc::clone(&worker);
            tokio::spawn(async move { worker.call("shorts.prepare", json!({}), &|_, _| {}).await })
        };
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        worker.cancel();
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), call)
            .await
            .expect("cancel returns promptly")
            .expect("task");
        assert!(matches!(result, Err(WorkerError::Cancelled)));
        assert!(
            worker.state.lock().await.running.is_none(),
            "worker process dropped"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Issue #53: Cancel must also stop what the worker started (FFmpeg for a clip import).
    #[cfg(unix)]
    #[tokio::test]
    async fn cancel_stops_the_workers_children_too() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("tf-tree-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let fake = dir.join("python");
        let pid_file = dir.join("child.pid");
        // Like a worker running FFmpeg: a child process does the work, the worker waits for it.
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nsleep 30 &\necho $! > '{}'\nwait\n",
                pid_file.display()
            ),
        )
        .expect("script");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let worker = Arc::new(Worker::new(Arc::new(|_| {})));
        worker
            .configure(Some(WorkerSpec {
                python: fake,
                package_dir: dir.clone(),
                shorts_root: None,
            }))
            .await;
        worker.begin_long_job();
        let call = {
            let worker = Arc::clone(&worker);
            tokio::spawn(async move { worker.call("shorts.add_clip", json!({}), &|_, _| {}).await })
        };
        let mut child_pid = String::new();
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            child_pid = std::fs::read_to_string(&pid_file)
                .unwrap_or_default()
                .trim()
                .to_owned();
            if !child_pid.is_empty() {
                break;
            }
        }
        assert!(!child_pid.is_empty(), "the fake worker started its child");
        worker.cancel();
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), call)
            .await
            .expect("cancel returns promptly")
            .expect("task");
        assert!(matches!(result, Err(WorkerError::Cancelled)));
        let mut alive = true;
        for _ in 0..40 {
            alive = std::process::Command::new("kill")
                .args(["-0", &child_pid])
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if !alive {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(
            !alive,
            "the worker's child ({child_pid}) was stopped with it"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    fn silent_worker(tag: &str) -> (Arc<Worker>, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("tf-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let fake = dir.join("python");
        std::fs::write(&fake, "#!/bin/sh\nsleep 30\n").expect("script");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        (Arc::new(Worker::new(Arc::new(|_| {}))), dir)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stop_ends_a_running_long_job_and_nothing_starts_after_it() {
        let (worker, dir) = silent_worker("stop");
        worker
            .configure(Some(WorkerSpec {
                python: dir.join("python"),
                package_dir: dir.clone(),
                shorts_root: None,
            }))
            .await;
        worker.begin_long_job();
        let call = {
            let worker = Arc::clone(&worker);
            tokio::spawn(async move { worker.call("shorts.assemble", json!({}), &|_, _| {}).await })
        };
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        // Waits behind the long job, and must not start a new worker once that is stopped.
        let queued = {
            let worker = Arc::clone(&worker);
            tokio::spawn(async move { worker.call("ping", json!({}), &|_, _| {}).await })
        };
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        tokio::time::timeout(std::time::Duration::from_secs(1), worker.stop())
            .await
            .expect("stop does not wait for the job");
        assert!(matches!(
            call.await.expect("task"),
            Err(WorkerError::Cancelled)
        ));
        assert!(matches!(
            queued.await.expect("task"),
            Err(WorkerError::Exited)
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancel_never_stops_a_light_call_and_reaches_a_queued_long_job() {
        let (worker, dir) = silent_worker("queued");
        worker
            .configure(Some(WorkerSpec {
                python: dir.join("python"),
                package_dir: dir.clone(),
                shorts_root: None,
            }))
            .await;
        // A light call holds the worker (it never answers); the long job queues behind it.
        let light = {
            let worker = Arc::clone(&worker);
            tokio::spawn(async move { worker.call("shorts.check", json!({}), &|_, _| {}).await })
        };
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        worker.begin_long_job();
        let long = {
            let worker = Arc::clone(&worker);
            tokio::spawn(async move { worker.call("shorts.prepare", json!({}), &|_, _| {}).await })
        };
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        worker.cancel();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(!light.is_finished(), "the light call is not cancelled");
        light.abort(); // releases the worker lock; the queued long job now reaches the worker
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), long)
            .await
            .expect("queued long job stops promptly")
            .expect("task");
        assert!(matches!(result, Err(WorkerError::Cancelled)));
        // The cancel was consumed: the next long job is not stopped by it.
        assert!(!worker.cancel_pending.load(Ordering::SeqCst));
        let _ = std::fs::remove_dir_all(dir);
    }
}
