<!--
  Screen 4 — Cast. A form generated from the worker's cast list: one card per visible entity
  with its category, the scenes it appears in, and its look (prefilled when the scenario has
  one). People and animals are never decided silently: they must be answered. "Approve cast"
  writes the looks into the scenario's visual_bible and approves the cast.
-->
<script lang="ts">
  import { castEntities, saveCast, type CastEntity } from "../lib/ipc";

  let {
    job,
    title,
    onBack,
    onApproved,
  }: { job: string; title: string; onBack: () => void; onApproved: () => void } = $props();

  let entities = $state<CastEntity[]>([]);
  let answers = $state<Record<string, string>>({});
  let loading = $state(true);
  let saving = $state(false);
  let error = $state<string | null>(null);
  let tried = $state(false);

  $effect(() => {
    const current = job;
    loading = true;
    error = null;
    castEntities(current)
      .then((form) => {
        if (current !== job) return;
        entities = form.entities;
        answers = Object.fromEntries(form.entities.map((e) => [e.entity, e.description ?? ""]));
      })
      .catch((e) => {
        if (current === job) error = String(e);
      })
      .finally(() => {
        if (current === job) loading = false;
      });
  });

  /** Entries that cannot be saved as they are: living beings or undescribed things left empty. */
  const missing = $derived(
    entities.filter((e) => !answers[e.entity]?.trim() && (e.ask_always || !e.description)),
  );

  async function approve() {
    tried = true;
    if (missing.length) return;
    saving = true;
    error = null;
    try {
      await saveCast(job, answers);
      onApproved();
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }

  const label = (category: string) => category.charAt(0).toUpperCase() + category.slice(1);
</script>

<section>
  <button class="back" onclick={onBack}>← Quality report</button>
  <h2>Cast</h2>
  <p class="lead">{title}</p>
  <p class="muted">
    Every visible thing gets one fixed look, used in every clip — otherwise the video model
    invents a different one each time. Approve or edit each look.
  </p>

  {#if loading}
    <p class="muted">Loading the cast…</p>
  {:else}
    {#if entities.length === 0 && !error}
      <p class="muted">Nothing visible needs casting.</p>
    {/if}
    <form onsubmit={(e) => { e.preventDefault(); approve(); }}>
      {#each entities as entity (entity.entity)}
        {@const empty = tried && missing.includes(entity)}
        <div class="card" class:must={entity.ask_always} class:empty>
          <div class="card-head">
            <strong>{entity.entity}</strong>
            <span class="badge">{label(entity.category)}</span>
            {#if entity.ask_always}<span class="badge must">You must decide</span>{/if}
            {#if !entity.description}<span class="badge new">Not described yet</span>{/if}
          </div>
          {#if entity.scenes.length}
            <p class="muted small">Appears in: {entity.scenes.join(", ")}</p>
          {/if}
          <textarea
            bind:value={answers[entity.entity]}
            rows="2"
            maxlength="2000"
            aria-label={`Look of ${entity.entity}`}
            placeholder={entity.attributes.length ? `Decide: ${entity.attributes.join(", ")}` : "Describe its look"}
          ></textarea>
          {#if entity.attributes.length}
            <p class="muted small">Decide: {entity.attributes.join(", ")}</p>
          {/if}
          {#if empty}
            <p class="error small">
              {entity.ask_always ? "People and animals are never chosen for you — describe this one." : "Describe this one."}
            </p>
          {/if}
        </div>
      {/each}

      {#if error}<p class="error">{error}</p>{/if}
      {#if tried && missing.length}
        <p class="error">Still to describe: {missing.map((e) => e.entity).join(", ")}</p>
      {/if}
      <button class="primary" type="submit" disabled={saving || entities.length === 0}>
        {saving ? "Saving…" : "Approve cast"}
      </button>
    </form>
  {/if}
</section>

<style>
  section { max-width: 820px; }
  .back { background: none; border: 0; padding: 0; color: inherit; opacity: 0.7; cursor: pointer; font: inherit; }
  .lead { font-weight: 600; }
  .card { border: 1px solid color-mix(in srgb, currentColor 15%, transparent); border-radius: 8px; padding: 0.75rem 1rem; margin: 0.75rem 0; }
  .card.must { border-color: color-mix(in srgb, #e67e22 60%, transparent); }
  .card.empty { border-color: #c0392b; }
  .card-head { display: flex; gap: 0.5rem; align-items: center; flex-wrap: wrap; }
  .badge { font-size: 0.75rem; padding: 0.1rem 0.5rem; border-radius: 999px; background: color-mix(in srgb, currentColor 12%, transparent); }
  .badge.must { background: color-mix(in srgb, #e67e22 35%, transparent); font-weight: 600; }
  .badge.new { background: color-mix(in srgb, #2980b9 30%, transparent); }
  textarea { width: 100%; box-sizing: border-box; margin-top: 0.5rem; font: inherit; padding: 0.5rem; border-radius: 6px; border: 1px solid color-mix(in srgb, currentColor 25%, transparent); background: transparent; color: inherit; }
  .primary { background: var(--accent); color: #222; border: 0; border-radius: 6px; padding: 0.5rem 1.2rem; font-weight: 600; margin-top: 0.5rem; }
  .primary:disabled { opacity: 0.5; }
  .muted { opacity: 0.7; }
  .small { font-size: 0.85rem; margin: 0.3rem 0 0; }
  .error { color: #c0392b; white-space: pre-wrap; }
</style>
