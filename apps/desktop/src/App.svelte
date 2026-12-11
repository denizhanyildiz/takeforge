<script lang="ts">
  import { appInfo, type AppInfo } from "./lib/ipc";

  // Fetched once on mount; no polling (PERFORMANCE.md rule 5).
  let info = $state<AppInfo | null>(null);
  let error = $state<string | null>(null);

  appInfo().then((i) => (info = i)).catch((e) => (error = String(e)));
</script>

<main>
  <h1>Takeforge</h1>
  {#if info}
    <p>v{info.version} · {info.heavyJobRunning ? "working" : "idle"}</p>
  {:else if error}
    <p class="error">Core not reachable: {error}</p>
  {:else}
    <p>Starting…</p>
  {/if}
</main>

<style>
  main { padding: 2rem; }
  h1 { color: var(--accent); margin: 0 0 0.5rem; }
  .error { color: #c0392b; }
</style>
