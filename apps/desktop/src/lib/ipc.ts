/**
 * Typed wrappers around Tauri commands.
 *
 * The UI never talks to providers, the network or the worker directly: every call goes through
 * the Rust core (AGENTS.md map). Keep one function per Rust `#[tauri::command]`, with matching
 * types. Rejected promises carry a plain-language message that can be shown as-is.
 */
import { invoke } from "@tauri-apps/api/core";

/** Mirrors `AppInfo` in `src-tauri/src/commands.rs`. */
export interface AppInfo {
  name: string;
  version: string;
  heavyJobRunning: boolean;
}

/** Mirrors `PipelineSettings` in `src-tauri/src/settings.rs`. */
export interface PipelineSettings {
  shortsRoot: string | null;
  python: string | null;
}

/** One line of the pipeline health checklist (from the worker's `shorts.health`). */
export interface HealthCheck {
  name: string;
  ok: boolean;
  remedy: string;
}

export interface PipelineHealth {
  ok: boolean;
  checks: HealthCheck[];
  voices: string[];
  python: string;
  root: string;
}

export const appInfo = () => invoke<AppInfo>("app_info");
export const getPipelineSettings = () => invoke<PipelineSettings>("get_pipeline_settings");
export const savePipelineSettings = (settings: PipelineSettings) =>
  invoke<void>("save_pipeline_settings", { settings });
export const suggestPython = (shortsRoot: string) =>
  invoke<string | null>("suggest_python", { shortsRoot });
export const pipelineHealth = () => invoke<PipelineHealth>("pipeline_health");

/** Mirrors `Step` in `src-tauri/src/jobs.rs`, in flow order. */
export type JobStep = "scenario" | "quality" | "narration" | "clips" | "assemble" | "done";

/** Mirrors `JobSummary` in `src-tauri/src/jobs.rs`. */
export interface JobSummary {
  id: string;
  path: string;
  title: string;
  step: JobStep;
  clipsDone: number;
  clipsTotal: number;
}

/** Mirrors `JobsList` in `src-tauri/src/commands.rs`. */
export interface JobsList {
  jobs: JobSummary[];
  /** Set when no pipeline folder is configured. */
  hint: string | null;
}

/** Jobs in the pipeline's output folder, newest first. Never starts the worker. */
export const listJobs = () => invoke<JobsList>("list_jobs");
