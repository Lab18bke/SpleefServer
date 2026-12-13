<script lang="ts">
  import { app } from "../app.svelte";
  import { api } from "../api";
  import { textures } from "../textures.svelte";
  import { formatBytes, formatMegabytes } from "../format";
  import { STATUS_COLOR, STATUS_LABEL } from "../software";
  import type { DragPayload, Instance } from "../types";
  import Screen from "../components/Screen.svelte";
  import McButton from "../components/McButton.svelte";
  import BlockIcon from "../components/BlockIcon.svelte";
  import PingBars from "../components/PingBars.svelte";
  import Formatted from "../components/Formatted.svelte";
  import { tooltip } from "../tooltip.svelte";

  let selectedId = $state<string | null>(null);
  let listFocused = $state(false);
  const selected = $derived(app.instances.find((instance) => instance.id === selectedId) ?? null);
  const active = $derived(app.overview.active);
  const selectedBusy = $derived(selected ? app.busy(selected.id) : null);
  const selectedIsActive = $derived(!!selected && active?.instanceId === selected.id);

  $effect(() => {
    if (!selectedId && app.instances.length) selectedId = app.instances[0]!.id;
    if (selectedId && !app.instances.some((instance) => instance.id === selectedId)) selectedId = app.instances[0]?.id ?? null;
  });

  $effect(() => {
    app.dropHandler = (payload: DragPayload) => {
      if (!payload.token) return;
      if (payload.names.length === 1 && payload.names[0]!.toLowerCase().endsWith(".jar")) {
        sessionStorage.setItem("spleef.dropToken", payload.token);
        void app.navigate({ name: "create" });
      } else {
        app.toast("warning", "Drop One JAR", "Drop a single Minecraft server .jar file to create an instance.", "item/barrier.png");
      }
    };
    return () => (app.dropHandler = null);
  });

  function open(instance: Instance) {
    void app.navigate({ name: "instance", id: instance.id, tab: "overview" });
  }

  function details(instance: Instance): string {
    const live = active?.instanceId === instance.id ? active : null;
    const ram = live?.usage ? `RAM ${formatBytes(live.usage.workingSetBytes)} (heap ${formatMegabytes(instance.maxRamMb)})` : `Heap ${formatMegabytes(instance.maxRamMb)}`;
    return `${instance.detection.softwareName} ${instance.detection.minecraftVersion ?? "?"}  ·  Java ${instance.effectiveRuntime}  ·  ${ram}`;
  }

  function keydown(event: KeyboardEvent) {
    if (!app.instances.length || app.modals.length || !listFocused) return;
    const index = app.instances.findIndex((instance) => instance.id === selectedId);
    if (event.key === "ArrowDown") {
      selectedId = app.instances[Math.min(app.instances.length - 1, index + 1)]!.id;
      event.preventDefault();
    } else if (event.key === "ArrowUp") {
      selectedId = app.instances[Math.max(0, index - 1)]!.id;
      event.preventDefault();
    } else if (event.key === "Enter" && selected) {
      open(selected);
    }
  }

  const startTip = $derived(
    active && selected && active.instanceId !== selected.id
      ? `${app.instanceName(active.instanceId)} is already running.\nOnly one server can run at a time.`
      : null,
  );
</script>

<svelte:window onkeydown={keydown} />

<Screen footerRows={2} headerHeight={44}>
  {#snippet header()}
    <div class="wordmark">
      <h1 class="mc mc-big">SpleefServer</h1>
    </div>
  {/snippet}

  <div
    class="list"
    role="listbox"
    tabindex="0"
    aria-label="Servers"
    onfocus={() => (listFocused = true)}
    onblur={() => (listFocused = false)}
  >
    {#if app.instances.length === 0}
      <div class="empty">
        <BlockIcon software="vanilla" size={96} spin />
        <p class="mc">No servers yet</p>
        <p class="mc c-gray">Create an instance from any Minecraft Java server JAR,<br />or drop a .jar file anywhere in this window.</p>
        <McButton label="Create Instance" w={150} onclick={() => app.navigate({ name: "create" })} />
      </div>
    {:else}
      <div class="entries">
        {#each app.instances as instance (instance.id)}
          {@const status = app.statusOf(instance.id)}
          {@const live = active?.instanceId === instance.id ? active : null}
          {@const icon = textures.instanceIcon(instance.id, instance.iconRevision)}
          {@const outcome = app.overview.outcomes[instance.id]}
          <div
            class="entry"
            class:selected={selectedId === instance.id}
            class:focused={listFocused}
            role="option"
            tabindex="-1"
            aria-selected={selectedId === instance.id}
            onmousedown={() => (selectedId = instance.id)}
            ondblclick={() => open(instance)}
          >
            <button
              class="icon"
              tabindex="-1"
              use:tooltip={live ? "Open console" : !active ? "Start server" : null}
              onclick={(event) => {
                event.stopPropagation();
                selectedId = instance.id;
                if (live) void app.navigate({ name: "instance", id: instance.id, tab: "console" });
                else if (!active) void app.startInstance(instance.id);
              }}
            >
              {#if icon}
                <img class="server-icon" src={icon} alt="" />
              {:else}
                <BlockIcon software={instance.detection.softwareId} size={52} />
              {/if}
              {#if live || !active}
                <span class="join">
                  {#if textures.url("gui/sprites/server_list/join.png")}
                    <img src={textures.url("gui/sprites/server_list/join.png")} alt="" class="join-off" />
                    <img src={textures.url("gui/sprites/server_list/join_highlighted.png")} alt="" class="join-on" />
                  {:else}
                    <span class="join-fallback mc">▶</span>
                  {/if}
                </span>
              {/if}
            </button>
            <div class="info">
              <div class="line">
                <span class="mc name">{instance.name}</span>
                <span class="right">
                  {#if live?.ping}
                    <span class="mc c-gray">{live.ping.onlinePlayers}<span class="c-dark">/</span>{live.ping.maxPlayers}</span>
                  {/if}
                  <PingBars {status} latency={live?.ping?.latencyMs ?? null} />
                </span>
              </div>
              <div class="mc motd">
                {#if status === "crashed" || status === "error"}
                  <span class="c-red">{outcome?.message ?? STATUS_LABEL[status]}</span>
                {:else if live?.ping?.motd}
                  <Formatted text={live.ping.motd} />
                {:else if instance.motd}
                  <Formatted text={instance.motd} />
                {:else}
                  <span class="c-dark">A Minecraft Server</span>
                {/if}
              </div>
              <div class="line">
                <span class="mc c-dark meta">{details(instance)}</span>
                <span class="mc status" style:color={STATUS_COLOR[status]}>{STATUS_LABEL[status]}</span>
              </div>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>

  {#snippet footer()}
    {#if selected}
      <p class="path mono" use:tooltip={selected.directory}>{selected.directory}</p>
    {/if}
    <div class="row">
      {#if selectedIsActive}
        <McButton
          label={active?.status === "stopping" ? "Stopping…" : "Stop Server"}
          w={100}
          disabled={!selected || !!selectedBusy || active?.status === "stopping"}
          onclick={() => selected && app.stopInstance(selected.id)}
        />
      {:else}
        <McButton
          label={selectedBusy === "start" ? "Starting…" : "Start Server"}
          w={100}
          disabled={!selected || !!active || !!selectedBusy}
          tip={startTip}
          onclick={() => selected && app.startInstance(selected.id)}
        />
      {/if}
      <McButton label="Open" w={100} disabled={!selected} onclick={() => selected && open(selected)} />
      <McButton label="Create Instance" w={100} onclick={() => app.navigate({ name: "create" })} />
    </div>
    <div class="row">
      <McButton label="Folder" w={74} disabled={!selected} onclick={() => selected && api.openInstanceDir(selected.id).catch((e) => app.error("Couldn't Open Folder", e))} />
      <McButton
        label="Delete"
        w={74}
        disabled={!selected || selectedIsActive || !!selectedBusy}
        tip={selectedIsActive ? "Stop the server before deleting it." : null}
        onclick={() => selected && app.deleteInstance(selected.id)}
      />
      <McButton label="Options" w={74} onclick={() => app.navigate({ name: "settings", section: "general" })} />
      <McButton label="Quit" w={74} onclick={() => app.requestClose()} />
    </div>
  {/snippet}
</Screen>

<style>
  .wordmark {
    position: relative;
  }
  h1 {
    margin: 0;
    color: #fff;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    outline: none;
  }
  .entries {
    width: calc(var(--u) * 330);
    max-width: calc(100% - var(--u) * 12);
    margin: 0 auto;
    padding: calc(var(--u) * 4) 0;
    display: flex;
    flex-direction: column;
  }
  .entry {
    display: flex;
    gap: calc(var(--u) * 3);
    height: calc(var(--u) * 36);
    padding: calc(var(--u) * 2);
    cursor: pointer;
  }
  .icon {
    position: relative;
    flex: none;
    width: calc(var(--u) * 32);
    height: calc(var(--u) * 32);
    padding: 0;
    border: 0;
    background: transparent;
    cursor: pointer;
    display: grid;
    place-items: center;
  }
  .server-icon {
    width: calc(var(--u) * 32);
    height: calc(var(--u) * 32);
  }
  .join {
    position: absolute;
    inset: 0;
    display: none;
    background: rgba(144, 144, 144, 0.63);
  }
  .join img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .join-on {
    display: none;
  }
  .icon:hover .join-on {
    display: block;
  }
  .icon:hover .join-off {
    display: none;
  }
  .join-fallback {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
  }
  .entry:hover .join {
    display: block;
  }
  .info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--u);
    padding-top: var(--u);
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(var(--u) * 6);
    min-width: 0;
  }
  .name {
    color: #fff;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .right {
    display: flex;
    align-items: center;
    gap: calc(var(--u) * 3);
    flex: none;
  }
  .motd {
    color: #808080;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .status {
    flex: none;
  }
  .empty {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: calc(var(--u) * 5);
    text-align: center;
  }
  .empty p {
    margin: 0;
  }
  .row {
    display: flex;
    gap: calc(var(--u) * 4);
  }
  .path {
    margin: 0;
    color: #707070;
    max-width: calc(var(--u) * 308);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
