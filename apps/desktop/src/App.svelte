<!--
  App shell: sidebar navigation + the active screen. Screens are plain components switched by
  state (no router dependency); each screen loads its own data when it opens.
-->
<script lang="ts">
  import { appInfo, type AppInfo } from "./lib/ipc";
  import PipelineSettings from "./screens/PipelineSettings.svelte";
  import Videos from "./screens/Videos.svelte";
  import Topic from "./screens/Topic.svelte";
  import Scenario from "./screens/Scenario.svelte";
  import Quality from "./screens/Quality.svelte";
  import Cast from "./screens/Cast.svelte";

  type Screen = "videos" | "settings" | "topic" | "scenario" | "quality" | "cast";
  let screen = $state<Screen>("videos");
  /** The job the Scenario, Quality and Cast screens work on. */
  let job = $state<{ path: string; title: string } | null>(null);

  function openJob(path: string, title: string, at: "scenario" | "quality") {
    job = { path, title };
    screen = at;
  }
  const openScenario = (path: string, title: string) => openJob(path, title, "scenario");
  let info = $state<AppInfo | null>(null);

  appInfo().then((i) => (info = i)).catch(() => (info = null));
</script>

<div class="shell">
  <nav>
    <h1>Takeforge</h1>
    <button class:active={screen !== "settings"} onclick={() => (screen = "videos")}>Videos</button>
    <button class:active={screen === "settings"} onclick={() => (screen = "settings")}>Settings</button>
    {#if info}<footer>v{info.version}</footer>{/if}
  </nav>
  <main>
    {#if screen === "settings"}
      <PipelineSettings />
    {:else}
      {#if screen === "topic"}
        <Topic onCreated={openScenario} onCancel={() => (screen = "videos")} />
      {:else if screen === "scenario" && job}
        {#key job.path}
          <Scenario
            job={job.path}
            title={job.title}
            onBack={() => (screen = "videos")}
            onSaved={(title) => job && (job = { ...job, title })}
            onNext={() => (screen = "quality")}
          />
        {/key}
      {:else if screen === "quality" && job}
        {#key job.path}
          <Quality
            job={job.path}
            title={job.title}
            onBack={() => (screen = "videos")}
            onFixScenario={() => (screen = "scenario")}
            onOpenCast={() => (screen = "cast")}
          />
        {/key}
      {:else if screen === "cast" && job}
        {#key job.path}
          <Cast
            job={job.path}
            title={job.title}
            onBack={() => (screen = "quality")}
            onApproved={() => (screen = "quality")}
          />
        {/key}
      {:else}
        <Videos
          onOpenSettings={() => (screen = "settings")}
          onNewVideo={() => (screen = "topic")}
          onOpenJob={openJob}
        />
      {/if}
    {/if}
  </main>
</div>

<style>
  .shell { display: grid; grid-template-columns: 200px 1fr; height: 100vh; }
  nav { display: flex; flex-direction: column; gap: 0.25rem; padding: 1rem; border-right: 1px solid color-mix(in srgb, currentColor 15%, transparent); }
  h1 { color: var(--accent); font-size: 1.25rem; margin: 0 0 1rem; }
  nav button { text-align: left; background: none; border: 0; padding: 0.5rem; border-radius: 6px; font: inherit; color: inherit; cursor: pointer; }
  nav button.active { background: color-mix(in srgb, var(--accent) 25%, transparent); }
  footer { margin-top: auto; opacity: 0.6; font-size: 0.8rem; }
  main { padding: 1.5rem 2rem; overflow: auto; }
</style>
