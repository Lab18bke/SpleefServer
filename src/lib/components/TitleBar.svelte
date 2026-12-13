<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { Minus, Square, X, Copy } from "@lucide/svelte";
  import { app } from "../app.svelte";
  import { STATUS_COLOR, STATUS_LABEL } from "../software";

  const appWindow = getCurrentWindow();
  let maximized = $state(false);

  $effect(() => {
    let unlisten: (() => void) | undefined;
    void appWindow.isMaximized().then((value) => (maximized = value));
    void appWindow
      .onResized(async () => {
        maximized = await appWindow.isMaximized();
      })
      .then((fn) => (unlisten = fn));
    return () => unlisten?.();
  });

  const active = $derived(app.overview.active);
</script>

<header class="titlebar" data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region>
    <img src="/logo.png" alt="" class="logo" data-tauri-drag-region />
    <span class="mc" data-tauri-drag-region>SpleefServer</span>
  </div>
  <div class="slot" data-tauri-drag-region>
    {#if active}
      <button class="pill mc" onclick={() => app.navigate({ name: "instance", id: active.instanceId, tab: "console" })}>
        <span class="dot" style:background={STATUS_COLOR[active.status]}></span>
        <span class="pill-name">{app.instanceName(active.instanceId)}</span>
        <span style:color={STATUS_COLOR[active.status]}>{STATUS_LABEL[active.status]}</span>
      </button>
    {/if}
  </div>
  <div class="controls">
    <button class="ctl" aria-label="Minimize" title="Minimize" onclick={() => appWindow.minimize()}><Minus size={14} /></button>
    <button class="ctl" aria-label={maximized ? "Restore" : "Maximize"} title={maximized ? "Restore" : "Maximize"} onclick={() => appWindow.toggleMaximize()}>
      {#if maximized}<Copy size={12} />{:else}<Square size={12} />{/if}
    </button>
    <button class="ctl close" aria-label="Close" title="Close" onclick={() => app.requestClose()}><X size={16} /></button>
  </div>
</header>

<style>
  .titlebar {
    position: relative;
    z-index: 500;
    height: var(--titlebar);
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    background: #000;
    border-bottom: var(--u) solid #2a2a2a;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: 8px;
    min-width: 0;
  }
  .logo {
    width: 16px;
    height: 16px;
  }
  .slot {
    display: flex;
    justify-content: center;
    min-width: 0;
  }
  .pill {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 22px;
    padding: 0 10px;
    background: #1a1a1a;
    border: var(--u) solid #3a3a3a;
    cursor: pointer;
    max-width: 420px;
  }
  .pill:hover {
    border-color: #fff;
  }
  .dot {
    width: 8px;
    height: 8px;
    flex: none;
  }
  .pill-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .controls {
    display: flex;
    justify-content: flex-end;
    height: 100%;
  }
  .ctl {
    width: 46px;
    height: 100%;
    display: grid;
    place-items: center;
    background: transparent;
    border: 0;
    color: #c8c8c8;
    cursor: pointer;
  }
  .ctl:hover {
    background: #2a2a2a;
    color: #fff;
  }
  .ctl.close:hover {
    background: #c42b1c;
  }
</style>
