<script lang="ts">
  import { app } from "./lib/app.svelte";
  import { textures } from "./lib/textures.svelte";
  import Panorama from "./lib/components/Panorama.svelte";
  import TitleBar from "./lib/components/TitleBar.svelte";
  import Toasts from "./lib/components/Toasts.svelte";
  import Modals from "./lib/components/Modals.svelte";
  import Tooltip from "./lib/components/Tooltip.svelte";
  import McButton from "./lib/components/McButton.svelte";
  import BlockIcon from "./lib/components/BlockIcon.svelte";
  import Home from "./lib/views/Home.svelte";
  import CreateInstance from "./lib/views/CreateInstance.svelte";
  import InstanceScreen from "./lib/views/InstanceScreen.svelte";
  import Settings from "./lib/views/Settings.svelte";

  $effect(() => {
    void app.init();
  });

  const blocked = $derived(app.modals.length > 0);

  function blockContextMenu(event: MouseEvent) {
    const target = event.target as HTMLElement | null;
    if (!target?.closest(".selectable, input, textarea, .cm-editor")) event.preventDefault();
  }
</script>

<svelte:window oncontextmenu={blockContextMenu} />

<Panorama />
<div class="shell">
  <TitleBar />
  <main class="main" inert={blocked}>
    {#if app.bootError}
      <div class="center">
        <BlockIcon software="unknown" size={96} />
        <h1 class="mc-title">SpleefServer couldn't start</h1>
        <p class="mc c-gray">{app.bootError}</p>
        <McButton label="Try Again" w={150} onclick={() => location.reload()} />
      </div>
    {:else if !app.ready}
      <div class="center">
        <p class="mc">Loading…</p>
      </div>
    {:else if app.route.name === "home"}
      <Home />
    {:else if app.route.name === "create"}
      <CreateInstance />
    {:else if app.route.name === "instance"}
      {#key app.route.id}
        <InstanceScreen id={app.route.id} tab={app.route.tab} />
      {/key}
    {:else}
      <Settings section={app.route.section} />
    {/if}
  </main>
</div>

{#if app.drag && app.dropHandler && !blocked}
  <div class="drop-overlay">
    <p class="mc">{app.route.name === "instance" ? "Drop to upload into this folder" : "Drop a server JAR to create an instance"}</p>
    <p class="mc c-gray">{app.drag.names.slice(0, 3).join(", ")}{app.drag.names.length > 3 ? ` and ${app.drag.names.length - 3} more` : ""}</p>
  </div>
{/if}

{#if app.ready && !textures.status.ready && textures.status.busy}
  <div class="tex-loading mc c-gray">Loading Minecraft textures…</div>
{/if}

<Toasts />
<Modals />
<Tooltip />

<style>
  .shell {
    position: relative;
    z-index: 1;
    height: 100%;
    display: grid;
    grid-template-rows: var(--titlebar) minmax(0, 1fr);
  }
  .main {
    min-height: 0;
    overflow: hidden;
  }
  .center {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: calc(var(--u) * 6);
    text-align: center;
  }
  .center h1,
  .center p {
    margin: 0;
  }
  .drop-overlay {
    position: fixed;
    inset: var(--titlebar) 0 0 0;
    z-index: 250;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: calc(var(--u) * 4);
    background: rgba(0, 0, 0, 0.7);
    box-shadow: inset 0 0 0 calc(var(--u) * 2) #fff;
    pointer-events: none;
  }
  .drop-overlay p {
    margin: 0;
  }
  .tex-loading {
    position: fixed;
    left: calc(var(--u) * 4);
    bottom: calc(var(--u) * 4);
    z-index: 100;
  }
</style>
