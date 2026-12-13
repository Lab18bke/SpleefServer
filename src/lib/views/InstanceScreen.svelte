<script lang="ts">
  import { app, type InstanceTab } from "../app.svelte";
  import { api } from "../api";
  import { STATUS_COLOR, STATUS_LABEL } from "../software";
  import Screen from "../components/Screen.svelte";
  import McButton from "../components/McButton.svelte";
  import Tabs from "../components/Tabs.svelte";
  import OverviewTab from "./instance/OverviewTab.svelte";
  import ConsoleTab from "./instance/ConsoleTab.svelte";
  import FilesTab from "./instance/FilesTab.svelte";
  import StartupTab from "./instance/StartupTab.svelte";

  interface Props {
    id: string;
    tab: InstanceTab;
  }

  let { id, tab }: Props = $props();

  const instance = $derived(app.instance(id));
  const status = $derived(app.statusOf(id));
  const active = $derived(app.overview.active);
  const isActive = $derived(active?.instanceId === id);
  const otherRunning = $derived(!!active && active.instanceId !== id);
  const busy = $derived(app.busy(id));

  const TABS: { id: InstanceTab; label: string }[] = [
    { id: "overview", label: "Overview" },
    { id: "console", label: "Console" },
    { id: "files", label: "Files" },
    { id: "startup", label: "Startup" },
  ];
</script>

{#if instance}
  <Screen>
    {#snippet header()}
      <div class="tabs-head">
        <Tabs tabs={TABS} active={tab} onselect={(next) => app.navigate({ name: "instance", id, tab: next })} />
      </div>
    {/snippet}

    {#if tab === "overview"}
      <OverviewTab {instance} />
    {:else if tab === "console"}
      <ConsoleTab {instance} />
    {:else if tab === "files"}
      <FilesTab {instance} />
    {:else}
      <StartupTab {instance} />
    {/if}

    {#snippet footer()}
      <p class="mc status-line">
        <span class="name">{instance.name}</span>
        <span class="c-dark"> - </span>
        <span style:color={STATUS_COLOR[status]}>{STATUS_LABEL[status]}</span>
        <span class="c-dark"> - </span>
        <span class="c-gray">{instance.detection.softwareName} {instance.detection.minecraftVersion ?? "?"}, Java {instance.effectiveRuntime}</span>
      </p>
      <div class="row">
        {#if isActive}
          <McButton
            label={status === "stopping" ? "Stopping…" : "Stop Server"}
            w={100}
            disabled={status === "stopping" || !active?.consoleAvailable || !!busy}
            tip={!active?.consoleAvailable ? "The console isn't connected, so the server can't be asked to stop. Use Force Stop." : null}
            onclick={() => app.stopInstance(id)}
          />
          <McButton label="Force Stop" w={100} tone="red" disabled={!!busy} onclick={() => app.forceStopInstance(id)} />
        {:else}
          <McButton
            label={busy === "start" ? "Starting…" : "Start Server"}
            w={100}
            disabled={otherRunning || !!busy}
            tip={otherRunning && active ? `${app.instanceName(active.instanceId)} is already running.\nOnly one server can run at a time on port 25565.` : null}
            onclick={() => app.startInstance(id)}
          />
          <McButton label="Open Folder" w={100} onclick={() => api.openInstanceDir(id).catch((e) => app.error("Couldn't Open Folder", e))} />
        {/if}
        <McButton label="Back" w={100} onclick={() => app.navigate({ name: "home" })} />
      </div>
    {/snippet}
  </Screen>
{:else}
  <div class="missing">
    <p class="mc">This instance no longer exists.</p>
    <McButton label="Back" w={100} onclick={() => app.navigate({ name: "home" })} />
  </div>
{/if}

<style>
  .tabs-head {
    position: absolute;
    inset: 0;
    background: rgba(0, 0, 0, 0.35);
  }
  :global(html.tex) .tabs-head {
    background: var(--t-tab-header) repeat;
    background-size: calc(var(--u) * 16) calc(var(--u) * 16);
  }
  .status-line {
    margin: 0;
    max-width: calc(100% - var(--u) * 20);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    color: #fff;
  }
  .row {
    display: flex;
    gap: calc(var(--u) * 4);
  }
  .missing {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: calc(var(--u) * 6);
  }
  .missing p {
    margin: 0;
  }
</style>
