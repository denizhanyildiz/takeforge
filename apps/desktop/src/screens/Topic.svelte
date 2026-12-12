<!--
  Screen 1 — Topic. The user types a topic; after a short pause in typing the worker checks it
  against produced videos (one timer per pause, none while idle — PERFORMANCE.md rule 5).
  Near-duplicates are blocked with the closest video shown; Create makes the job folder and
  hands over to the Scenario screen.
-->
<script lang="ts">
  import { checkTopic, createJob, type TopicCheck } from "../lib/ipc";

  let {
    onCreated,
    onCancel,
  }: { onCreated: (job: string, topic: string) => void; onCancel: () => void } = $props();

  /** Pause in typing before the duplicate check runs. */
  const DEBOUNCE_MS = 450;
  /** Shorter input is not checked (nothing meaningful to compare yet). */
  const MIN_CHARS = 4;

  let topic = $state("");
  let result = $state<TopicCheck | null>(null);
  let checking = $state(false);
  let creating = $state(false);
  let error = $state<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** Increments per check so a slow, older reply never overwrites a newer one. */
  let seq = 0;

  const trimmed = $derived(topic.trim());
  const closest = $derived(result?.matches[0]);
  const canCreate = $derived(
    trimmed.length >= MIN_CHARS && !checking && !creating && result !== null && !result.blocked,
  );

  function onInput(e: Event & { currentTarget: HTMLInputElement }) {
    // Read the field itself: the bound state may not be updated yet when this handler runs.
    topic = e.currentTarget.value;
    clearTimeout(timer);
    timer = undefined;
    result = null;
    error = null;
    if (topic.trim().length < MIN_CHARS) {
      checking = false;
      return;
    }
    // "Checking…" appears only once the pause is over and the check really starts; Create stays
    // disabled meanwhile because `result` is null.
    checking = false;
    seq++; // a reply still in flight for older text must not land
    timer = setTimeout(runCheck, DEBOUNCE_MS);
  }

  async function runCheck() {
    timer = undefined;
    checking = true;
    const mine = ++seq;
    const text = topic.trim();
    try {
      const r = await checkTopic(text);
      if (mine === seq) result = r;
    } catch (e) {
      if (mine === seq) error = String(e);
    } finally {
      if (mine === seq) checking = false;
    }
  }

  async function create() {
    if (!canCreate) return;
    creating = true;
    error = null;
    try {
      const { job } = await createJob(trimmed);
      onCreated(job, trimmed);
    } catch (e) {
      error = String(e);
    } finally {
      creating = false;
    }
  }

  $effect(() => () => clearTimeout(timer));

  const percent = (score: number) => `${Math.round(score * 100)}%`;
  const label = (m: { title?: string; topic?: string }) => m.title || m.topic || "an earlier video";
</script>

<section>
  <button class="back" onclick={onCancel}>← Videos</button>
  <h2>New video</h2>
  <p class="lead">What should the video teach? One how-to topic, in English or Turkish.</p>

  <form onsubmit={(e) => { e.preventDefault(); create(); }}>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      value={topic}
      oninput={onInput}
      placeholder="e.g. How to poach an egg"
      aria-label="Topic"
      maxlength="200"
      autofocus
    />
    <button class="primary" type="submit" disabled={!canCreate}>
      {creating ? "Creating…" : "Create"}
    </button>
  </form>

  <div class="status" aria-live="polite">
    {#if error}
      <p class="error">{error}</p>
    {:else if checking}
      <p class="muted">Checking earlier videos…</p>
    {:else if result?.blocked && closest}
      <p class="error">
        Too similar to “{label(closest)}” ({percent(closest.score)} alike). The channel never
        repeats a topic — choose a different one.
      </p>
    {:else if result && closest && closest.score > 0.5}
      <p class="ok">
        Looks new. Closest earlier video: “{label(closest)}” ({percent(closest.score)} alike).
      </p>
    {:else if result}
      <p class="ok">Looks new — nothing similar has been made.</p>
    {:else if trimmed.length > 0 && trimmed.length < MIN_CHARS}
      <p class="muted">Keep typing…</p>
    {/if}
  </div>
</section>

<style>
  section { max-width: 720px; }
  .back { background: none; border: 0; padding: 0; color: inherit; opacity: 0.7; cursor: pointer; font: inherit; }
  .lead { opacity: 0.8; }
  form { display: flex; gap: 0.5rem; margin-top: 1rem; }
  input { flex: 1; font: inherit; padding: 0.55rem 0.7rem; border-radius: 6px; border: 1px solid color-mix(in srgb, currentColor 25%, transparent); background: transparent; color: inherit; }
  .primary { background: var(--accent); color: #222; border: 0; border-radius: 6px; padding: 0.4rem 1rem; font-weight: 600; }
  .primary:disabled { opacity: 0.5; }
  .status { min-height: 3rem; margin-top: 0.75rem; }
  .muted { opacity: 0.7; }
  .error { color: #c0392b; }
  .ok { color: #2e9e5b; }
</style>
