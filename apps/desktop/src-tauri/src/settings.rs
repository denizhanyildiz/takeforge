//! Persistent pipeline settings (Settings → Video engine).
//!
//! Stored as a small JSON file in the OS app-config directory. A missing or unreadable file is
//! not an error: we fall back to auto-detection of the legacy pipeline in its usual place.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::worker::WorkerSpec;

/// Where the legacy shorts pipeline lives and which Python runs it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineSettings {
    /// Legacy pipeline folder (contains the `shorts` package).
    pub shorts_root: Option<PathBuf>,
    /// Python interpreter of the pipeline's virtual environment.
    pub python: Option<PathBuf>,
}

impl PipelineSettings {
    /// Read settings from `path`; fall back to auto-detection when absent or unreadable.
    pub fn load_or_detect(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| home_dir().map(|h| Self::detect_in(&h)).unwrap_or_default())
    }

    /// Write settings atomically (temp file, fsync, rename), creating the directory if needed.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        use std::io::Write;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        {
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(text.as_bytes())?;
            // Flush to disk before the rename so a crash never leaves an empty settings file.
            file.sync_all()?;
        }
        std::fs::rename(tmp, path)
    }

    /// Look for the pipeline in `<home>/Documents/shorts` and its virtual environment.
    pub fn detect_in(home: &Path) -> Self {
        // The pipeline code lives in Takeforge since TF-00096; the folder holds its data: the
        // legacy checkout, or the folder "Create a Takeforge folder" makes (TF-00098).
        let Some(root) = ["shorts", "Takeforge"]
            .iter()
            .map(|name| home.join("Documents").join(name))
            .find(|root| root.join("settings.json").is_file())
        else {
            return Self::default();
        };
        let python = python_in(&root);
        Self {
            shorts_root: Some(root),
            python,
        }
    }

    /// Launch spec for the worker, or `None` until both paths are known.
    pub fn worker_spec(&self, package_dir: &Path) -> Option<WorkerSpec> {
        Some(WorkerSpec {
            python: self.python.clone()?,
            package_dir: package_dir.to_path_buf(),
            shorts_root: Some(self.shorts_root.clone()?),
        })
    }
}

/// The virtual-environment interpreter inside a pipeline folder, if any.
pub fn python_in(root: &Path) -> Option<PathBuf> {
    [
        "venv/bin/python",
        ".venv/bin/python",
        "venv/Scripts/python.exe",
        ".venv/Scripts/python.exe",
    ]
    .iter()
    .map(|rel| root.join(rel))
    .find(|p| p.is_file())
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("takeforge-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn detects_pipeline_and_venv() {
        let home = temp_home("detect");
        let root = home.join("Documents/shorts");
        std::fs::create_dir_all(&root).expect("mkdir");
        std::fs::write(root.join("settings.json"), "{}").expect("write");
        std::fs::create_dir_all(root.join("venv/bin")).expect("mkdir");
        std::fs::write(root.join("venv/bin/python"), "").expect("write");
        let s = PipelineSettings::detect_in(&home);
        assert_eq!(s.shorts_root.as_deref(), Some(root.as_path()));
        assert_eq!(s.python, Some(root.join("venv/bin/python")));
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn save_then_load_round_trips() {
        let home = temp_home("save");
        let path = home.join("config/pipeline.json");
        let s = PipelineSettings {
            shorts_root: Some("/x".into()),
            python: Some("/y".into()),
        };
        s.save(&path).expect("save");
        assert_eq!(PipelineSettings::load_or_detect(&path), s);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn spec_needs_both_paths() {
        let s = PipelineSettings {
            shorts_root: Some("/x".into()),
            python: None,
        };
        assert!(s.worker_spec(Path::new("/w")).is_none());
    }
}
