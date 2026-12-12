<!--
  Videos: the home screen. Lists every job in the pipeline's output folder with its current
  step (inferred in Rust from files on disk; the worker is not started). Loads when the screen
  opens — no polling (PERFORMANCE.md rule 5). "New video" opens the Topic screen; a job at the
  scenario or review step opens that screen; other rows only select until their screens exist.
-->
<script lang="ts">
  import { listJobs, type JobStep, type JobSummary } from "../lib/ipc";

  let {
    onOpenSettings,
    onNewVideo,
    onOpenJob,
  }: {
    onOpenSettings: () => void;
    onNewVideo: () => void;
    onOpenJob: (job: string, title: string, at: "scenario" | "quality") => void;
  } = $props();

  function openRow(job: JobSummary) {
    selected = job.id;
    if (job.step === "scenario" || job.step === "quality") {
      onOpenJob(job.path, job.title || job.id, job.step);
    }
  }

  let jobs = $state<JobSummary[]>([]);
  let hint = $state<string | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let selected = $state<string | null>(null);

  const STEP_LABELS: Record<JobStep, string> = {
    scenario: "Scenario",
    quality: "Review",
    narration: "Narration",
    clips: "Clips",
    assemble: "Assemble",
    done: "Done",
  };

  /** Date and time from the `YYYYMMDD-HHMM_` folder prefix; empty if the name has none. */
  function jobDate(id: string): string {
    const m = /^(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})_/.exec(id);
    if (!m) return "";
    const [y, mo, d, h, mi] = m.slice(1).map(Number) as [number, number, number, number, number];
    const date = new Date(y, mo - 1, d, h, mi);
    if (Number.isNaN(date.getTime())) return "";
    return date.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  }

  async function load() {
    loading = true;
    error = null;
    try {
      const list = await listJobs();
      jobs = list.jobs;
      hint = list.hint;
    } catch (e) {
      jobs = [];
      error = String(e);
    } finally {
      loading = false;
    }
  }

  load();
</script>

<section>
  <header>
    <h2>Videos</h2>
    <div class="actions">
      <button onclick={load} disabled={loading}>{loading ? "Loading…" : "Refresh"}</button>
      <button class="primary" onclick={onNewVideo} disabled={hint !== null}>New video</button>
    </div>
  </header>

  {#if error}
    <p class="error">{error}</p>
  {:else if hint}
    <div class="empty">
      <p>{hint}</p>
      <button onclick={onOpenSettings}>Open Settings → Pipeline</button>
    </div>
  {:else if !loading && jobs.length === 0}
    <div class="empty">
      <p>No videos yet. Check that the pipeline folder is right in Settings → Pipeline.</p>
      <button onclick={onOpenSettings}>Open Settings → Pipeline</button>
    </div>
  {:else}
    <ul>
      {#each jobs as job (job.id)}
        <li>
          <button
            class="row"
            class:selected={selected === job.id}
            aria-pressed={selected === job.id}
            onclick={() => openRow(job)}
          >
            <span class="title">{job.title || job.id}</span>
            <span class="date">{jobDate(job.id)}</span>
            <span class="badge step-{job.step}">{STEP_LABELS[job.step]}</span>
            <span class="clips">
              {job.clipsTotal > 0 ? `${job.clipsDone}/${job.clipsTotal} clips` : ""}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  section { max-width: 880px; }
  header { display: flex; align-items: center; justify-content: space-between; }
  .actions { display: flex; gap: 0.5rem; }
  .primary { background: var(--accent); color: #222; border: 0; border-radius: 6px; padding: 0.4rem 0.9rem; font-weight: 600; }
  .primary:disabled { opacity: 0.5; }
  ul { list-style: none; padding: 0; margin: 1rem 0; }
  /* The list is capped at 500 rows in Rust; skip layout/paint of off-screen rows. */
  li { content-visibility: auto; contain-intrinsic-size: auto 2.75rem; }
  .row {
    display: grid; grid-template-columns: 1fr 11rem 6.5rem 6rem; gap: 0.75rem; align-items: center;
    width: 100%; text-align: left; background: none; border: 0; border-radius: 6px;
    padding: 0.6rem 0.5rem; font: inherit; color: inherit; cursor: pointer;
    border-bottom: 1px solid color-mix(in srgb, currentColor 10%, transparent);
  }
  .row:hover { background: color-mix(in srgb, currentColor 6%, transparent); }
  .row.selected { background: color-mix(in srgb, var(--accent) 25%, transparent); }
  .title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
  .date, .clips { opacity: 0.7; font-size: 0.9rem; }
  .clips { text-align: right; }
  .badge { justify-self: start; font-size: 0.8rem; padding: 0.15rem 0.55rem; border-radius: 999px; background: color-mix(in srgb, currentColor 12%, transparent); }
  .step-quality { background: color-mix(in srgb, #e67e22 30%, transparent); }
  .step-clips, .step-assemble { background: color-mix(in srgb, #2980b9 30%, transparent); }
  .step-done { background: color-mix(in srgb, #2e9e5b 35%, transparent); }
  .empty { margin-top: 2rem; opacity: 0.9; }
  .error { color: #c0392b; }
</style>
