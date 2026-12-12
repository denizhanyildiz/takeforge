<!--
  Screen 2 — Scenario, manual hand-off. Step 1 copies the full writing prompt (legacy rules +
  topic + exact JSON shape) for the user's own Claude/ChatGPT/Gemini chat; step 2 takes the
  pasted reply, which the worker validates against the legacy schema and saves as
  `scenario.json` (the previous file is kept as `scenario.prev.json`).
-->
<script lang="ts">
  import { saveScenario, scenarioPrompt, type SavedScenario } from "../lib/ipc";

  let {
    job,
    title,
    onBack,
    onSaved,
    onNext,
  }: {
    job: string;
    title: string;
    onBack: () => void;
    onSaved: (title: string) => void;
    onNext: () => void;
  } = $props();

  let prompt = $state<string | null>(null);
  let promptError = $state<string | null>(null);
  let copied = $state(false);
  let reply = $state("");
  let saving = $state(false);
  let saveError = $state<string | null>(null);
  let saved = $state<SavedScenario | null>(null);
  let promptBox = $state<HTMLTextAreaElement | null>(null);

  // Load the prompt when the screen opens (and again if it is ever reused for another job).
  $effect(() => {
    const current = job;
    prompt = null;
    promptError = null;
    scenarioPrompt(current)
      .then((r) => {
        if (current === job) prompt = r.prompt;
      })
      .catch((e) => {
        if (current === job) promptError = String(e);
      });
  });

  async function copyPrompt() {
    if (!prompt) return;
    try {
      await navigator.clipboard.writeText(prompt);
      copied = true;
    } catch {
      // Clipboard API refused: select the text so the user can press Cmd/Ctrl+C.
      promptBox?.select();
      copied = false;
      promptError = "Copying was blocked — the prompt is selected below; press Cmd/Ctrl+C.";
    }
  }

  async function validateAndSave() {
    saving = true;
    saveError = null;
    saved = null;
    try {
      saved = await saveScenario(job, reply);
      if (saved.scenario.title) onSaved(saved.scenario.title);
    } catch (e) {
      saveError = String(e);
    } finally {
      saving = false;
    }
  }

  const blocking = $derived(saved?.slop.filter((f) => f.severity === "block") ?? []);
</script>

<section>
  <button class="back" onclick={onBack}>← Videos</button>
  <h2>Scenario</h2>
  <p class="lead">{title}</p>

  <div class="step">
    <h3>1. Copy the writing prompt</h3>
    <p class="muted">
      Paste it into your own Claude, ChatGPT or Gemini chat. It holds the channel's accuracy,
      voice and video-prompt rules and the exact JSON shape to reply with.
    </p>
    {#if promptError}<p class="error">{promptError}</p>{/if}
    <div class="row">
      <button class="primary" onclick={copyPrompt} disabled={!prompt}>
        {prompt ? "Copy prompt" : "Preparing prompt…"}
      </button>
      {#if copied}<span class="ok">Copied — now paste it into your chat.</span>{/if}
    </div>
    {#if prompt}
      <details>
        <summary>Show the prompt</summary>
        <textarea bind:this={promptBox} readonly rows="10" value={prompt}></textarea>
      </details>
    {/if}
  </div>

  <div class="step">
    <h3>2. Paste the chat's reply</h3>
    <textarea
      bind:value={reply}
      rows="12"
      placeholder="Paste the JSON reply here (a ```json block is fine too)"
      aria-label="Chat reply"
    ></textarea>
    <div class="row">
      <button class="primary" onclick={validateAndSave} disabled={saving || !reply.trim()}>
        {saving ? "Checking…" : "Validate & save"}
      </button>
    </div>
    {#if saveError}<p class="error">{saveError}</p>{/if}
  </div>

  {#if saved}
    <div class="step saved" aria-live="polite">
      <h3 class="ok">Saved: {saved.scenario.title || "Untitled"}</h3>
      {#if saved.topic_warning}<p class="warn">{saved.topic_warning}</p>{/if}
      {#if saved.scenario.verified_steps?.steps?.length}
        <p class="muted">Verified steps</p>
        <ol>
          {#each saved.scenario.verified_steps.steps as step, i (i)}<li>{step}</li>{/each}
        </ol>
      {/if}
      <p class="muted">{saved.scenario.scenes.length} scenes + outro</p>
      <ol class="scenes">
        {#each saved.scenario.scenes as scene, i (i)}<li>{scene.narration}</li>{/each}
      </ol>

      {#if saved.slop.length || saved.realism.length}
        <h4>Findings</h4>
        {#if blocking.length}
          <p class="error">
            {blocking.length} blocking finding{blocking.length > 1 ? "s" : ""}: ask the chat to
            rewrite those lines and paste the reply again.
          </p>
        {/if}
        <ul class="findings">
          {#each saved.slop as f, i (`s${i}`)}
            <li class:bad={f.severity === "block"}>
              <b>{f.severity}</b> · {f.where}: {f.message}
            </li>
          {/each}
          {#each saved.realism as f, i (`r${i}`)}
            <li><b>video</b> · {f.where}: {f.message}</li>
          {/each}
        </ul>
      {:else}
        <p class="ok">No findings.</p>
      {/if}
      <button class="primary next" onclick={onNext}>Continue to quality report →</button>
    </div>
  {/if}
</section>

<style>
  section { max-width: 820px; }
  .back { background: none; border: 0; padding: 0; color: inherit; opacity: 0.7; cursor: pointer; font: inherit; }
  .lead { font-weight: 600; }
  .step { margin-top: 1.5rem; }
  .row { display: flex; gap: 0.75rem; align-items: center; margin: 0.5rem 0; }
  textarea { width: 100%; box-sizing: border-box; font: 0.9rem ui-monospace, monospace; padding: 0.6rem; border-radius: 6px; border: 1px solid color-mix(in srgb, currentColor 25%, transparent); background: transparent; color: inherit; }
  .primary { background: var(--accent); color: #222; border: 0; border-radius: 6px; padding: 0.4rem 1rem; font-weight: 600; }
  .primary:disabled { opacity: 0.5; }
  .muted { opacity: 0.7; }
  .error { color: #c0392b; white-space: pre-wrap; }
  .ok { color: #2e9e5b; }
  .warn { color: #b9770e; }
  .findings { padding-left: 1.1rem; }
  .findings li { margin: 0.25rem 0; }
  .findings li.bad { color: #c0392b; }
  .scenes li { margin: 0.2rem 0; }
  .next { margin-top: 1rem; }
</style>
