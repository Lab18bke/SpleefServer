<script lang="ts">
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { app } from "../../app.svelte";
  import { api } from "../../api";
  import { formatBytes, formatDate, formatDuration, formatMegabytes } from "../../format";
  import { STATUS_COLOR, STATUS_LABEL } from "../../software";
  import type { ConnectionInfo, Instance } from "../../types";
  import McButton from "../../components/McButton.svelte";
  import PingBars from "../../components/PingBars.svelte";

  interface Props {
    instance: Instance;
  }

  let { instance }: Props = $props();
  let connection = $state<ConnectionInfo | null>(null);
  let now = $state(Date.now());

  const live = $derived(app.overview.active?.instanceId === instance.id ? app.overview.active : null);
  const status = $derived(app.statusOf(instance.id));
  const outcome = $derived(app.overview.outcomes[instance.id]);

  const CONFIDENCE: Record<string, { text: string; tone: string }> = {
    high: { text: "High", tone: "c-green" },
    medium: { text: "Medium", tone: "c-yellow" },
    low: { text: "Low", tone: "c-gold" },
    unknown: { text: "Unknown", tone: "c-gold" },
  };

  $effect(() => {
    void api.connection().then((info) => (connection = info));
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  async function copy(text: string, what: string) {
    try {
      await writeText(text);
      app.toast("info", "Copied", `${what} copied to the clipboard.`, "item/paper.png");
    } catch (error) {
      app.error("Couldn't Copy", error);
    }
  }

  async function rename() {
    const next = await app.prompt("Rename Instance", "New name for this instance", instance.name, "Rename");
    if (next === null || next.trim() === instance.name) return;
    try {
      await api.renameInstance(instance.id, next);
      await app.refreshInstance(instance.id);
    } catch (error) {
      app.error("Couldn't Rename", error);
    }
  }

  async function downloadJava() {
    const major = instance.effectiveRuntime;
    if (await app.requestRuntime(major, `Java ${major} is required for this server, but it isn't installed yet.`, false)) {
      await app.refreshInstance(instance.id);
    }
  }
</script>

<div class="scroll">
  <div class="columns">
    <div class="column">
      {#if outcome && !live && (outcome.status === "crashed" || outcome.status === "error")}
        <p class="mc c-red banner">{outcome.message}</p>
      {/if}

      <h3 class="mc panel-heading">Server</h3>
      <div class="rows">
        <div class="stat-row mc"><span>Status</span><span style:color={STATUS_COLOR[status]}>{STATUS_LABEL[status]}</span></div>
        <div class="stat-row mc"><span>Process Memory</span><span>{live?.usage ? formatBytes(live.usage.workingSetBytes) : "-"}</span></div>
        <div class="stat-row mc"><span>Java Heap Limit</span><span>{formatMegabytes(instance.maxRamMb)}</span></div>
        <div class="stat-row mc"><span>CPU</span><span>{live?.usage?.cpuPercent != null ? `${live.usage.cpuPercent.toFixed(1)}%` : "-"}</span></div>
        <div class="stat-row mc"><span>Uptime</span><span>{live ? formatDuration(now - live.startedAtMs) : "-"}</span></div>
        <div class="stat-row mc"><span>Players</span><span>{live?.ping ? `${live.ping.onlinePlayers} / ${live.ping.maxPlayers}` : "-"}</span></div>
        <div class="stat-row mc">
          <span>Latency</span>
          <span class="inline"><PingBars {status} latency={live?.ping?.latencyMs ?? null} />{live?.ping ? `${live.ping.latencyMs} ms` : "-"}</span>
        </div>
        <div class="stat-row mc"><span>Process ID</span><span>{live?.pid ?? "-"}</span></div>
      </div>
      {#if live?.ping?.sample.length}
        <p class="mc c-gray small">Online: {live.ping.sample.join(", ")}</p>
      {/if}
      <p class="mc c-dark small">Process memory is what Windows reports for java.exe. The heap limit is the -Xmx setting; the process always uses somewhat more.</p>
      {#if live?.reconnected}
        <p class="mc c-aqua small">
          Reconnected after SpleefServer restarted. {live.consoleAvailable ? "Recent console history was restored." : "The console couldn't be reattached."}
        </p>
      {/if}

      <h3 class="mc panel-heading">Connect</h3>
      <div class="rows">
        <div class="stat-row mc">
          <span>This PC</span>
          <span class="inline"><span class="selectable">localhost:25565</span><McButton label="Copy" w={40} onclick={() => copy("localhost:25565", "Local address")} /></span>
        </div>
        {#each connection?.lanAddresses ?? [] as lan (lan.address)}
          <div class="stat-row mc">
            <span>{lan.preferred ? "LAN" : `LAN (${lan.interface})`}</span>
            <span class="inline"><span class="selectable">{lan.address}:25565</span><McButton label="Copy" w={40} onclick={() => copy(`${lan.address}:25565`, "LAN address")} /></span>
          </div>
        {/each}
      </div>
      <p class="mc c-gray small">
        localhost works on this computer. The LAN address works for devices on the same network. Players on the internet also need Windows Firewall to allow Java and your router to forward TCP port 25565.
      </p>
    </div>

    <div class="column">
      <h3 class="mc panel-heading">Software</h3>
      <div class="rows">
        <div class="stat-row mc"><span>Server</span><span>{instance.detection.softwareName}</span></div>
        <div class="stat-row mc"><span>Minecraft</span><span>{instance.detection.minecraftVersion ?? "Unknown"}</span></div>
        <div class="stat-row mc">
          <span>Detection</span>
          <span class={CONFIDENCE[instance.detection.versionConfidence]?.tone}>{CONFIDENCE[instance.detection.versionConfidence]?.text}</span>
        </div>
        {#if instance.detection.versionSource}<div class="stat-row mc"><span>Read From</span><span>{instance.detection.versionSource}</span></div>{/if}
        {#if instance.detection.loaderVersion}<div class="stat-row mc"><span>Loader</span><span>{instance.detection.loaderVersion}</span></div>{/if}
        {#if instance.detection.classFileJava}<div class="stat-row mc"><span>Compiled For</span><span>Java {instance.detection.classFileJava}</span></div>{/if}
        <div class="stat-row mc"><span>Original File</span><span class="ellipsis">{instance.originalJarName}</span></div>
      </div>
      {#each instance.detection.notes as note (note)}<p class="mc c-gray small">{note}</p>{/each}

      <h3 class="mc panel-heading">Java</h3>
      <div class="rows">
        <div class="stat-row mc">
          <span>Selected</span>
          <span>Java {instance.effectiveRuntime} <span class="c-gray">({instance.runtimeAutomatic ? "auto" : "manual"})</span>{#if !instance.runtimeInstalled}<span class="c-gold"> missing</span>{/if}</span>
        </div>
        <div class="stat-row mc"><span>Minimum</span><span>Java {instance.requirement.minimum}</span></div>
        <div class="stat-row mc"><span>Recommended</span><span>Java {instance.requirement.recommended}</span></div>
        {#if instance.requirement.maximum}<div class="stat-row mc"><span>Maximum</span><span>Java {instance.requirement.maximum}</span></div>{/if}
        <div class="stat-row mc"><span>Known Compatible</span><span>{instance.requirement.compatible.join(", ")}</span></div>
        <div class="stat-row mc">
          <span>Confidence</span>
          <span class={CONFIDENCE[instance.requirement.confidence]?.tone}>{CONFIDENCE[instance.requirement.confidence]?.text}</span>
        </div>
      </div>
      {#each instance.requirement.reasons as reason (reason)}<p class="mc c-gray small">{reason}</p>{/each}
      {#if !instance.runtimeInstalled}
        <div class="center"><McButton label="Download Java {instance.effectiveRuntime}" w={150} onclick={downloadJava} /></div>
      {/if}

      <h3 class="mc panel-heading">Instance</h3>
      <div class="rows">
        <div class="stat-row mc"><span>Name</span><span class="inline"><span class="ellipsis">{instance.name}</span><McButton label="Rename" w={50} onclick={rename} /></span></div>
        <div class="stat-row mc"><span>Memory</span><span>{formatMegabytes(instance.minRamMb)} - {formatMegabytes(instance.maxRamMb)}</span></div>
        <div class="stat-row mc"><span>EULA</span><span class={instance.eulaAccepted ? "c-green" : "c-gold"}>{instance.eulaAccepted ? "Accepted" : "Not accepted"}</span></div>
        <div class="stat-row mc"><span>Created</span><span>{formatDate(instance.createdAt)}</span></div>
        <div class="stat-row mc"><span>Last Started</span><span>{formatDate(instance.lastStartedAt)}</span></div>
      </div>
      <p class="mono path selectable">{instance.directory}</p>
      <p class="mono path selectable">SHA-256 {instance.jarSha256}</p>
    </div>
  </div>
</div>

<style>
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .columns {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, calc(var(--u) * 240)));
    justify-content: center;
    gap: 0 calc(var(--u) * 16);
    padding: 0 calc(var(--u) * 8) calc(var(--u) * 10);
  }
  .column {
    min-width: 0;
  }
  .rows {
    display: flex;
    flex-direction: column;
  }
  .stat-row {
    min-height: calc(var(--u) * 12);
    align-items: center;
  }
  .inline {
    display: inline-flex;
    align-items: center;
    gap: calc(var(--u) * 4);
    min-width: 0;
  }
  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: calc(var(--u) * 140);
  }
  .small {
    margin: calc(var(--u) * 3) calc(var(--u) * 3) 0;
  }
  .banner {
    margin: calc(var(--u) * 6) 0 0;
    padding: calc(var(--u) * 4);
    background: rgba(80, 0, 0, 0.45);
    box-shadow: inset 0 0 0 var(--u) #a33;
  }
  .center {
    display: flex;
    justify-content: center;
    margin-top: calc(var(--u) * 4);
  }
  .path {
    margin: calc(var(--u) * 3) calc(var(--u) * 3) 0;
    color: #808080;
    word-break: break-all;
  }
</style>
