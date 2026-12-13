<script lang="ts">
  import { untrack } from "svelte";
  import { app, type Modal } from "../app.svelte";
  import { api, toAppError } from "../api";
  import { formatBytes } from "../format";
  import type { RemoteRuntime } from "../types";
  import Dialog from "./Dialog.svelte";
  import McButton from "./McButton.svelte";
  import McField from "./McField.svelte";
  import XpBar from "./XpBar.svelte";

  const top = $derived<Modal | undefined>(app.modals[app.modals.length - 1]);

  let promptValue = $state("");
  let remote = $state<RemoteRuntime | null>(null);
  let remoteError = $state<string | null>(null);
  let installError = $state<string | null>(null);
  let installing = $state(false);
  let preparedFor: Modal | null = null;

  $effect(() => {
    const modal = top;
    if (!modal || modal === preparedFor) return;
    preparedFor = modal;
    if (modal.kind === "prompt") promptValue = modal.value;
    if (modal.kind === "runtime") {
      remote = null;
      remoteError = null;
      installError = null;
      installing = false;
      void api
        .remoteRuntime(modal.major)
        .then((info) => (remote = info))
        .catch((error) => (remoteError = toAppError(error).message));
      const resume = untrack(() => !!app.runtimeProgress[modal.major]);
      if (modal.autoStart || resume) void untrack(() => install(modal));
    }
  });

  async function install(modal: Extract<Modal, { kind: "runtime" }>) {
    if (installing) return;
    installing = true;
    installError = null;
    try {
      await api.installRuntime(modal.major);
      installing = false;
      modal.resolve(true);
    } catch (error) {
      installing = false;
      const appError = toAppError(error);
      installError = appError.code === "cancelled" ? "The download was cancelled." : appError.message;
    }
  }

  const progress = $derived(top?.kind === "runtime" ? app.runtimeProgress[top.major] : undefined);
  const phaseText = $derived.by(() => {
    if (!progress) return installing ? "Preparing…" : "";
    switch (progress.phase) {
      case "resolving":
        return "Finding the official Eclipse Temurin build…";
      case "downloading":
        return `Downloading ${formatBytes(progress.downloadedBytes)} / ${formatBytes(progress.totalBytes)}${progress.bytesPerSecond ? `  (${formatBytes(progress.bytesPerSecond)}/s)` : ""}`;
      case "verifying":
        return "Verifying SHA-256 checksum…";
      case "extracting":
        return `Extracting ${progress.extractedEntries} / ${progress.totalEntries} files…`;
      case "validating":
        return "Testing java.exe -version…";
      default:
        return "";
    }
  });
  const fraction = $derived.by(() => {
    if (!progress) return 0;
    if (progress.phase === "downloading" && progress.totalBytes > 0) return progress.downloadedBytes / progress.totalBytes;
    if (progress.phase === "extracting" && progress.totalEntries > 0) return progress.extractedEntries / progress.totalEntries;
    return progress.phase === "validating" || progress.phase === "verifying" ? 1 : 0;
  });
</script>

{#if top}
  {#key top}
    {#if top.kind === "confirm"}
      <Dialog title={top.title} onclose={() => top.resolve(false)}>
        <p>{top.message}</p>
        {#if top.detail}<p class="c-gray">{top.detail}</p>{/if}
        {#snippet actions()}
          <McButton label="Cancel" w={100} onclick={() => top.resolve(false)} />
          <McButton label={top.confirmLabel} w={top.confirmLabel.length > 12 ? 150 : 100} tone={top.danger ? "red" : "default"} onclick={() => top.resolve(true)} />
        {/snippet}
      </Dialog>
    {:else if top.kind === "prompt"}
      <Dialog title={top.title} onclose={() => top.resolve(null)}>
        <p class="c-gray">{top.label}</p>
        <McField bind:value={promptValue} autofocus onenter={() => top.resolve(promptValue)} />
        {#snippet actions()}
          <McButton label="Cancel" w={100} onclick={() => top.resolve(null)} />
          <McButton label={top.confirmLabel} w={top.confirmLabel.length > 12 ? 150 : 100} tone={top.confirmLabel.startsWith("Delete") ? "red" : "default"} onclick={() => top.resolve(promptValue)} />
        {/snippet}
      </Dialog>
    {:else if top.kind === "eula"}
      <Dialog title="Minecraft EULA" width={270} onclose={() => top.resolve(false)}>
        <p>Before <span class="c-yellow">{top.instanceName}</span> can run, you must agree to the Minecraft End User License Agreement.</p>
        <p class="c-gray">The server refuses to start until eula=true is set in eula.txt. SpleefServer never accepts it for you.</p>
        <div class="row">
          <McButton label="Open EULA in Browser" w={150} onclick={() => api.openEula()} />
        </div>
        {#snippet actions()}
          <McButton label="I Do Not Agree" w={110} onclick={() => top.resolve(false)} />
          <McButton label="I Agree" w={110} onclick={() => top.resolve(true)} />
        {/snippet}
      </Dialog>
    {:else if top.kind === "trust"}
      <Dialog title="Run This Server JAR?" width={290} onclose={() => top.resolve(false)}>
        <p>Server JARs are programs. Starting <span class="c-yellow">{top.instance.name}</span> runs <span class="c-yellow">{top.instance.originalJarName}</span> on this computer.</p>
        <p class="c-gray">Only continue if it came from a source you trust, like the official Paper, Purpur, Fabric, Forge or Mojang websites. SpleefServer remembers your choice for this instance.</p>
        <p class="c-gray">Detected: {top.instance.detection.softwareName} {top.instance.detection.minecraftVersion ?? "(unknown version)"}</p>
        <p class="mono hash">SHA-256 {top.instance.jarSha256}</p>
        {#snippet actions()}
          <McButton label="Cancel" w={100} onclick={() => top.resolve(false)} />
          <McButton label="I Trust It" w={100} onclick={() => top.resolve(true)} />
        {/snippet}
      </Dialog>
    {:else if top.kind === "runtime"}
      <Dialog title="Java {top.major} Required" width={270} onclose={installing ? undefined : () => top.resolve(false)}>
        <p>{top.reason}</p>
        <p class="c-gray">
          SpleefServer downloads a portable Eclipse Temurin {remote ? remote.imageType.toUpperCase() : "runtime"} into its own folder. Nothing is installed system-wide.
        </p>
        <p class="c-gray">
          {remote ? `${remote.releaseName}, ${formatBytes(remote.sizeBytes)}` : remoteError ? remoteError : "Looking up the latest build…"}
        </p>
        {#if installing || progress}
          <div class="progress">
            <XpBar value={fraction} indeterminate={!progress || progress.phase === "resolving"} />
            <span class="c-gray">{phaseText}</span>
          </div>
        {/if}
        {#if installError}<p class="c-red">{installError}</p>{/if}
        {#snippet actions()}
          {#if installing}
            <McButton label="Cancel Download" w={150} tone="red" onclick={() => api.cancelRuntime(top.major)} />
          {:else}
            <McButton label="Not Now" w={100} onclick={() => top.resolve(false)} />
            <McButton label={installError ? "Try Again" : `Download Java ${top.major}`} w={130} onclick={() => install(top)} />
          {/if}
        {/snippet}
      </Dialog>
    {:else if top.kind === "close"}
      <Dialog title="Quit SpleefServer?" width={270} onclose={() => top.resolve("cancel")}>
        <p><span class="c-yellow">{top.serverName}</span> is still running.</p>
        <p class="c-gray">Quitting doesn't stop the server. It keeps running in the background and SpleefServer reconnects to it next time you open the app.</p>
        {#snippet actions()}
          <McButton label="Cancel" w={80} onclick={() => top.resolve("cancel")} />
          <McButton label="Stop and Quit" w={100} tone="red" onclick={() => top.resolve("stop")} />
          <McButton label="Keep Running" w={100} onclick={() => top.resolve("keep")} />
        {/snippet}
      </Dialog>
    {/if}
  {/key}
{/if}

<style>
  .row {
    display: flex;
    justify-content: center;
    margin: calc(var(--u) * 2) 0;
  }
  .progress {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: calc(var(--u) * 4);
    margin: calc(var(--u) * 4) 0;
  }
  .hash {
    color: #8a8a8a;
    word-break: break-all;
    font-size: 11px;
  }
</style>
