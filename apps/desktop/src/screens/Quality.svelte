<!--
  Screen 3 — Quality report. One report for the job: Cast, AI slop and Veo realism, each line with
  a severity badge. Runs when the screen opens or on "Re-check" — never on a timer
  (PERFORMANCE.md rule 5). Fixes happen on the Cast and Scenario screens for now.
-->
<script lang="ts">
  import { checkJob, type QualityReport } from "../lib/ipc";

  let {
    job,
    title,
    onBack,
    onFixScenario,
    onOpenCast,
  }: {
    job: string;
    title: string;
    onBack: () => void;
    onFixScenario: () => void;
    onOpenCast: () => void;
  } = $props();

  let report = $state<QualityReport | null>(null);
  let checking = $state(false);
  let error = $state<string | null>(null);

  async function recheck() {
    checking = true;
    error = null;
    try {
      report = await checkJob(job);
    } catch (e) {
      report = null;
      error = String(e);
    } finally {
      checking = false;
    }
  }

  // Check once when the screen opens (and again if it is ever reused for another job).
  $effect(() => {
    void job;
    recheck();
  });

  const blocking = $derived(report?.slop.filter((f) => f.severity === "block") ?? []);
  const warnings = $derived(report?.slop.filter((f) => f.severity !== "block") ?? []);
</script>

<section>
  <button class="back" onclick={onBack}>← Videos</button>
  <div class="head">
    <div>
      <h2>Quality report</h2>
      <p class="lead">{title}</p>
    </div>
    <button onclick={recheck} disabled={checking}>{checking ? "Checking…" : "Re-check"}</button>
  </div>

  {#if error}
    <p class="error">{error}</p>
    <button onclick={onFixScenario}>Fix in scenario</button>
  {:else if report}
    <div class="verdict" class:ready={report.ready} aria-live="polite">
      {#if report.ready}
        <strong>Ready</strong> — the cast is approved and nothing blocks the narration.
      {:else}
        <strong>Fix these first</strong>
        {#if !report.cast.ok}· approve the cast{/if}
        {#if blocking.length}· rewrite {blocking.length} blocked line{blocking.length > 1 ? "s" : ""}{/if}
      {/if}
    </div>

    <h3>Cast <span class="badge" class:ok={report.cast.ok} class:block={!report.cast.ok}>{report.cast.ok ? "approved" : "block"}</span></h3>
    {#if report.cast.problems.length}
      <ul>
        {#each report.cast.problems as problem, i (i)}
          <li><span class="badge block">block</span> {problem}</li>
        {/each}
      </ul>
    {/if}
    <button class:primary={!report.cast.ok} onclick={onOpenCast}>
      {report.cast.ok ? "Review cast" : "Answer cast questions"}
    </button>

    <h3>AI slop <span class="count">{report.slop.length}</span></h3>
    {#if report.slop.length}
      <ul>
        {#each [...blocking, ...warnings] as f, i (i)}
          <li>
            <span class="badge" class:block={f.severity === "block"} class:warn={f.severity !== "block"}>{f.severity}</span>
            <b>{f.where}</b>: {f.message}
          </li>
        {/each}
      </ul>
      <button class:primary={blocking.length > 0} onclick={onFixScenario}>Fix in scenario</button>
    {:else}
      <p class="ok">No AI-slop findings.</p>
    {/if}

    <h3>Veo realism <span class="count">{report.realism.length}</span></h3>
    {#if report.realism.length}
      <p class="muted">Warnings: the clip may break physics. Rewrite the prompt if a risk is real.</p>
      <ul>
        {#each report.realism as f, i (i)}
          <li><span class="badge warn">warn</span> <b>{f.where}</b>: {f.message}</li>
        {/each}
      </ul>
      <button onclick={onFixScenario}>Fix in scenario</button>
    {:else}
      <p class="ok">No realism risks.</p>
    {/if}
  {:else}
    <p class="muted">Checking…</p>
  {/if}
</section>

<style>
  section { max-width: 820px; }
  .back { background: none; border: 0; padding: 0; color: inherit; opacity: 0.7; cursor: pointer; font: inherit; }
  .head { display: flex; justify-content: space-between; align-items: center; }
  .lead { font-weight: 600; margin-top: 0; }
  .verdict { padding: 0.75rem 1rem; border-radius: 8px; background: color-mix(in srgb, #c0392b 18%, transparent); }
  .verdict.ready { background: color-mix(in srgb, #2e9e5b 22%, transparent); }
  h3 { margin-top: 1.5rem; display: flex; align-items: center; gap: 0.5rem; }
  ul { list-style: none; padding: 0; }
  li { margin: 0.4rem 0; line-height: 1.4; }
  .badge { display: inline-block; font-size: 0.75rem; font-weight: 600; padding: 0.1rem 0.5rem; border-radius: 999px; text-transform: uppercase; }
  .badge.block { background: color-mix(in srgb, #c0392b 35%, transparent); }
  .badge.warn { background: color-mix(in srgb, #e67e22 35%, transparent); }
  .badge.ok { background: color-mix(in srgb, #2e9e5b 35%, transparent); }
  .count { font-size: 0.8rem; opacity: 0.6; }
  .primary { background: var(--accent); color: #222; border: 0; border-radius: 6px; padding: 0.4rem 1rem; font-weight: 600; }
  .muted { opacity: 0.7; }
  .error { color: #c0392b; white-space: pre-wrap; }
  .ok { color: #2e9e5b; }
</style>
