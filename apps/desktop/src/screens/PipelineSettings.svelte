<!--
  Settings → Pipeline: where the shorts pipeline lives and whether everything it needs works.
  Replaces every "check your setup in the terminal" step (ADR-0006). The health check runs only
  when the screen opens or the user asks — never on a timer.
-->
<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import {
    getPipelineSettings,
    pipelineHealth,
    savePipelineSettings,
    suggestPython,
    type PipelineHealth,
    type PipelineSettings,
  } from "../lib/ipc";

  let settings = $state<PipelineSettings>({ shortsRoot: null, python: null });
  let health = $state<PipelineHealth | null>(null);
  let checking = $state(false);
  let error = $state<string | null>(null);

  async function runHealth() {
    checking = true;
    error = null;
    try {
      health = await pipelineHealth();
    } catch (e) {
      health = null;
      error = String(e);
    } finally {
      checking = false;
    }
  }

  async function chooseFolder() {
    try {
      const dir = await open({ directory: true, title: "Choose the shorts pipeline folder" });
      if (typeof dir !== "string") return;
      settings.shortsRoot = dir;
      settings.python = (await suggestPython(dir)) ?? settings.python;
    } catch (e) {
      error = `Could not open the folder picker: ${e}`;
      return;
    }
    await save();
  }

  async function choosePython() {
    try {
      const file = await open({ directory: false, title: "Choose the pipeline's Python" });
      if (typeof file !== "string") return;
      settings.python = file;
    } catch (e) {
      error = `Could not open the file picker: ${e}`;
      return;
    }
    await save();
  }

  async function save() {
    try {
      await savePipelineSettings(settings);
      await runHealth();
    } catch (e) {
      error = String(e);
    }
  }

  getPipelineSettings()
    .then((s) => {
      settings = s;
      if (s.shortsRoot && s.python) return runHealth();
    })
    .catch((e) => (error = String(e)));
</script>

<section>
  <h2>Pipeline</h2>

  <div class="field">
    <span class="label">Pipeline folder</span>
    <code>{settings.shortsRoot ?? "Not chosen"}</code>
    <button onclick={chooseFolder}>Choose…</button>
  </div>
  <div class="field">
    <span class="label">Python</span>
    <code>{settings.python ?? "Not chosen"}</code>
    <button onclick={choosePython}>Choose…</button>
  </div>

  <div class="health">
    <div class="row">
      <h3>Health check</h3>
      <button onclick={runHealth} disabled={checking || !settings.shortsRoot || !settings.python}>
        {checking ? "Checking…" : "Check again"}
      </button>
    </div>
    {#if error}
      <p class="error">{error}</p>
    {/if}
    {#if health}
      <ul>
        {#each health.checks as check (check.name)}
          <li class:bad={!check.ok}>
            <span aria-hidden="true">{check.ok ? "✓" : "✗"}</span>
            {check.name}
            {#if !check.ok}<small>{check.remedy}</small>{/if}
          </li>
        {/each}
      </ul>
      {#if health.ok}<p class="ok">Everything the pipeline needs is ready.</p>{/if}
    {/if}
  </div>
</section>

<style>
  section { max-width: 720px; }
  .field { display: grid; grid-template-columns: 9rem 1fr auto; gap: 0.75rem; align-items: center; margin: 0.5rem 0; }
  .label { font-weight: 600; }
  code { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; opacity: 0.85; }
  .health { margin-top: 1.5rem; }
  .row { display: flex; align-items: center; justify-content: space-between; }
  ul { list-style: none; padding: 0; }
  li { padding: 0.35rem 0; display: flex; gap: 0.5rem; align-items: baseline; }
  li span { color: #2e9e5b; font-weight: 700; }
  li.bad span { color: #c0392b; }
  small { opacity: 0.8; margin-left: 0.5rem; }
  .error { color: #c0392b; }
  .ok { color: #2e9e5b; }
</style>
