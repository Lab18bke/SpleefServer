<script lang="ts">
  import { app, type SettingsSection } from "../app.svelte";
  import { api, toAppError } from "../api";
  import { textures } from "../textures.svelte";
  import { formatBytes, formatDate, formatMegabytes } from "../format";
  import type { LocalVersion, RuntimeView, StorageUsage, Theme } from "../types";
  import Screen from "../components/Screen.svelte";
  import McButton from "../components/McButton.svelte";
  import McToggle from "../components/McToggle.svelte";
  import McSlider from "../components/McSlider.svelte";
  import XpBar from "../components/XpBar.svelte";
  import ItemIcon from "../components/ItemIcon.svelte";

  interface Props {
    section: SettingsSection;
  }

  let { section }: Props = $props();

  const THEMES: Theme[] = ["panorama", "deepslate", "classic"];
  const THEME_LABEL: Record<Theme, string> = { panorama: "Panorama", deepslate: "Deepslate", classic: "Dirt" };
  const TITLES: Record<SettingsSection, string> = {
    general: "Options",
    runtimes: "Java Runtimes",
    storage: "Storage",
    textures: "Textures",
    about: "About SpleefServer",
  };
  const totalMb = Math.max(1024, Math.floor(app.memory.totalBytes / 1_048_576));
  const sliderMax = Math.max(1024, Math.floor(totalMb / 512) * 512);

  let defaultMin = $state(app.settings.defaultMinRamMb);
  let defaultMax = $state(app.settings.defaultMaxRamMb);
  let runtimes = $state<RuntimeView[]>([]);
  let selectedRuntime = $state<number | null>(null);
  let runtimeBusy = $state(false);
  let usage = $state<StorageUsage | null>(null);
  let migrating = $state(false);
  let versions = $state<LocalVersion[]>([]);
  let selectedVersion = $state<string | null>(null);
  let textureBusy = $state(false);

  const runtime = $derived(runtimes.find((entry) => entry.major === selectedRuntime) ?? null);
  const downloads = $derived(Object.values(app.runtimeProgress));

  async function loadRuntimes() {
    try {
      runtimes = await api.runtimes();
      if (selectedRuntime === null || !runtimes.some((entry) => entry.major === selectedRuntime)) selectedRuntime = runtimes[0]?.major ?? null;
    } catch (error) {
      app.error("Couldn't Load Runtimes", error);
    }
  }

  $effect(() => {
    if (section === "runtimes") void loadRuntimes();
    if (section === "storage") void api.storageUsage().then((value) => (usage = value)).catch(() => undefined);
    if (section === "textures") {
      void api.textureVersions().then((value) => {
        versions = value;
        selectedVersion = textures.status.version ?? value[0]?.id ?? null;
      });
    }
  });

  $effect(() => {
    if (section === "runtimes" && downloads.length === 0) void loadRuntimes();
  });

  function go(next: SettingsSection) {
    void app.navigate({ name: "settings", section: next });
  }

  async function verify() {
    if (!runtime) return;
    runtimeBusy = true;
    try {
      const record = await api.verifyRuntime(runtime.major);
      app.toast(record.verified ? "success" : "warning", record.verified ? "Runtime Verified" : "Verification Failed", record.verificationMessage ?? "", "item/spyglass.png");
      await loadRuntimes();
    } catch (error) {
      app.error("Couldn't Verify", error);
    } finally {
      runtimeBusy = false;
    }
  }

  async function remove() {
    if (!runtime) return;
    const target = runtime;
    const ok = await app.confirm({
      title: `Remove Java ${target.major}?`,
      message: target.usedBy.length
        ? `${target.usedBy.join(", ")} use Java ${target.major} and will need it downloaded again before starting.`
        : `No instance uses Java ${target.major}.`,
      detail: `This frees ${formatBytes(target.sizeBytes)}.`,
      confirmLabel: "Remove",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.removeRuntime(target.major);
      await loadRuntimes();
      await app.refreshInstances();
    } catch (error) {
      app.error("Couldn't Remove Runtime", error);
    }
  }

  async function install(major: number) {
    await app.requestRuntime(major, `Download Eclipse Temurin Java ${major} for your instances.`, true);
    await loadRuntimes();
  }

  async function moveStorage() {
    try {
      const picked = await api.pickStorageLocation();
      if (!picked) return;
      const ok = await app.confirm({
        title: "Move SpleefServer Data?",
        message: `Everything will be copied to ${picked.target}, verified, and then removed from the old location.`,
        detail: "Large worlds can take a while to copy.",
        confirmLabel: "Move Data",
      });
      if (!ok) return;
      migrating = true;
      const result = await api.migrateStorage(picked.token);
      app.storage = result.info;
      await app.refreshInstances();
      usage = await api.storageUsage();
      app.toast("success", "Storage Moved", `SpleefServer now stores its data in ${result.info.root}`, "item/chest_minecart.png");
      if (result.cleanupWarning) app.toast("warning", "Old Files Remain", result.cleanupWarning, "gui/sprites/world_list/warning.png");
    } catch (error) {
      app.error("Storage Wasn't Moved", error);
    } finally {
      migrating = false;
    }
  }

  async function useVersion() {
    if (!selectedVersion) return;
    textureBusy = true;
    try {
      await api.importTextures(selectedVersion);
      app.toast("success", "Textures Loaded", `Using textures from Minecraft ${textures.status.version}`, "item/painting.png");
    } catch (error) {
      app.error("Couldn't Load Textures", error);
    } finally {
      textureBusy = false;
    }
  }

  async function downloadTextures() {
    const ok = await app.confirm({
      title: "Download From Mojang?",
      message: "SpleefServer will download the latest official Minecraft client (about 30 MB) from Mojang, verify it, take the interface textures and panorama, then delete it.",
      confirmLabel: "Download",
    });
    if (!ok) return;
    textureBusy = true;
    try {
      await api.downloadTextures();
      app.toast("success", "Textures Downloaded", `Using textures from Minecraft ${textures.status.version}`, "item/painting.png");
    } catch (error) {
      app.error("Couldn't Download Textures", toAppError(error));
    } finally {
      textureBusy = false;
    }
  }

  function progressValue(progress: (typeof downloads)[number]): number {
    if (progress.phase === "downloading" && progress.totalBytes) return progress.downloadedBytes / progress.totalBytes;
    if (progress.phase === "extracting" && progress.totalEntries) return progress.extractedEntries / progress.totalEntries;
    return 0;
  }
</script>

<Screen title={TITLES[section]} footerRows={section === "runtimes" || section === "textures" || section === "storage" ? 2 : 1}>
  <div class="scroll">
    {#if section === "general"}
      <div class="grid">
        <McButton label="Background: {THEME_LABEL[app.settings.theme]}" w={150} onclick={() => app.saveSettings({ theme: THEMES[(THEMES.indexOf(app.settings.theme) + 1) % THEMES.length]! })} />
        <McToggle label="Panorama Motion" value={app.settings.panoramaMotion} disabled={app.settings.theme !== "panorama"} onchange={(value) => app.saveSettings({ panoramaMotion: value })} />
        <McToggle label="Interface Sounds" value={app.settings.uiSounds} onchange={(value) => app.saveSettings({ uiSounds: value })} />
        <McToggle label="Console Timestamps" value={app.settings.consoleTimestamps} onchange={(value) => app.saveSettings({ consoleTimestamps: value })} />
        <McToggle label="Confirm Stop" value={app.settings.confirmStop} tip="Ask before stopping a running server." onchange={(value) => app.saveSettings({ confirmStop: value })} />
        <McToggle
          label="Confirm File Delete"
          value={app.settings.confirmFileDelete}
          tip="Ask before deleting single files. Folders and worlds always ask."
          onchange={(value) => app.saveSettings({ confirmFileDelete: value })}
        />
        <McSlider label="New Min Memory" bind:value={defaultMin} min={512} max={sliderMax} step={256} format={formatMegabytes} w={150} onchange={(value) => app.saveSettings({ defaultMinRamMb: Math.min(value, defaultMax) })} />
        <McSlider
          label="New Max Memory"
          bind:value={defaultMax}
          min={512}
          max={sliderMax}
          step={256}
          format={formatMegabytes}
          w={150}
          onchange={(value) => app.saveSettings({ defaultMaxRamMb: value, defaultMinRamMb: Math.min(defaultMin, value) })}
        />
      </div>
      <div class="grid gap-top">
        <McButton label="Java Runtimes..." w={150} onclick={() => go("runtimes")} />
        <McButton label="Storage..." w={150} onclick={() => go("storage")} />
        <McButton label="Textures..." w={150} onclick={() => go("textures")} />
        <McButton label="About..." w={150} onclick={() => go("about")} />
      </div>
    {:else if section === "runtimes"}
      <div class="list">
        {#each runtimes as entry (entry.major)}
          <button class="entry item focused" class:selected={selectedRuntime === entry.major} onclick={() => (selectedRuntime = entry.major)}>
            <ItemIcon path="item/experience_bottle.png" size={32} />
            <span class="item-text">
              <span class="mc">Java {entry.major} <span class="c-gray">{entry.distribution} {entry.version}</span></span>
              <span class="mc {entry.verified ? 'c-green' : 'c-gold'}">{entry.verified ? "Verified" : "Not verified"}{#if entry.inUse}<span class="c-aqua"> - in use by the running server</span>{/if}</span>
              <span class="mc c-dark">{entry.usedBy.length ? `Used by ${entry.usedBy.join(", ")}` : "Not used by any instance"} - {formatBytes(entry.sizeBytes)}</span>
            </span>
          </button>
        {/each}
        {#each downloads as progress (progress.major)}
          <div class="entry item">
            <ItemIcon path="item/experience_bottle.png" size={32} />
            <span class="item-text">
              <span class="mc">Java {progress.major} <span class="c-gray">{progress.phase}…</span></span>
              <XpBar value={progressValue(progress)} indeterminate={progress.phase === "resolving" || progress.phase === "verifying" || progress.phase === "validating"} />
            </span>
          </div>
        {/each}
        {#if runtimes.length === 0 && downloads.length === 0}
          <p class="mc c-gray empty">No Java runtimes yet. SpleefServer downloads the right one when an instance needs it.</p>
        {/if}
      </div>
      {#if runtime}
        <p class="mono detail">{runtime.directory}</p>
        <p class="mc c-dark detail-text">Checked {formatDate(runtime.verifiedAt)}{runtime.verificationMessage ? `: ${runtime.verificationMessage}` : ""}</p>
      {/if}
    {:else if section === "storage"}
      <div class="rows">
        <div class="stat-row mc"><span>Instances</span><span>{usage ? formatBytes(usage.instancesBytes) : "Measuring…"}</span></div>
        <div class="stat-row mc"><span>Java Runtimes</span><span>{usage ? formatBytes(usage.runtimesBytes) : "Measuring…"}</span></div>
        <div class="stat-row mc"><span>Textures</span><span>{usage ? formatBytes(usage.assetsBytes) : "Measuring…"}</span></div>
        <div class="stat-row mc"><span>Database and Settings</span><span>{usage ? formatBytes(usage.otherBytes) : "Measuring…"}</span></div>
        <div class="stat-row mc"><span>Free on Drive</span><span>{usage?.freeBytes != null ? formatBytes(usage.freeBytes) : "-"}</span></div>
      </div>
      <p class="mc center-text">Data Folder</p>
      <p class="mono detail center-text selectable">{app.storage?.root}</p>
      <p class="mc c-gray detail-text center-text">
        Moving copies every instance, runtime and setting to a new folder and checks the copy before removing anything. Nothing is deleted if the move fails.
      </p>
      {#if migrating}
        <div class="progress"><XpBar value={0} indeterminate /><span class="mc c-gray">Copying and verifying…</span></div>
      {/if}
    {:else if section === "textures"}
      <p class="mc c-gray detail-text center-text">
        SpleefServer doesn't include Minecraft's artwork. It reads textures, the font, the panorama and sounds from your own Minecraft Java installation.
      </p>
      <p class="mc center-text">
        {#if textures.status.ready}
          Using Minecraft {textures.status.version} <span class="c-gray">({textures.status.origin === "mojang" ? "downloaded from Mojang" : "local installation"})</span>
        {:else}
          <span class="c-gold">No textures loaded. Using built-in fallback styling.</span>
        {/if}
      </p>
      <div class="list">
        {#each versions as version (version.id)}
          <button class="entry item focused" class:selected={selectedVersion === version.id} onclick={() => (selectedVersion = version.id)}>
            <ItemIcon path="item/painting.png" size={32} />
            <span class="item-text">
              <span class="mc">Minecraft {version.id}{#if textures.status.version === version.id}<span class="c-green"> (in use)</span>{/if}</span>
              <span class="mc c-gray">{version.kind === "release" ? "Release" : "Snapshot"}</span>
            </span>
          </button>
        {:else}
          <p class="mc c-gray empty">No Minecraft 1.20.2 or newer installation with a client JAR was found.</p>
        {/each}
      </div>
    {:else}
      <div class="about">
        <img src="/logo.png" alt="" class="about-logo" />
        <p class="mc mc-big">SpleefServer</p>
        <p class="mc c-gray">Version {app.version}</p>
      </div>
      <div class="rows">
        <div class="stat-row mc"><span>Java Database</span><span>Revision {app.compatibilityRevision}</span></div>
        <div class="stat-row mc"><span>System Memory</span><span>{formatBytes(app.memory.totalBytes)}</span></div>
        <div class="stat-row mc"><span>Server Port</span><span>25565</span></div>
        <div class="stat-row mc"><span>Textures</span><span>{textures.status.ready ? `Minecraft ${textures.status.version}` : "Fallback"}</span></div>
      </div>
      <p class="mc c-dark detail-text center-text">
        Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
      </p>
    {/if}
  </div>

  {#snippet footer()}
    {#if section === "runtimes"}
      <div class="row">
        <McButton label="Verify" w={74} disabled={!runtime || runtimeBusy} onclick={verify} />
        <McButton
          label="Remove"
          w={74}
          tone="red"
          disabled={!runtime || runtime.inUse}
          tip={runtime?.inUse ? "Stop the server using this runtime first." : null}
          onclick={remove}
        />
        {#each [17, 21] as major (major)}
          <McButton label="Get Java {major}" w={74} disabled={runtimes.some((r) => r.major === major) || !!app.runtimeProgress[major]} onclick={() => install(major)} />
        {/each}
      </div>
      <div class="row">
        {#each [8, 25] as major (major)}
          <McButton label="Get Java {major}" w={74} disabled={runtimes.some((r) => r.major === major) || !!app.runtimeProgress[major]} onclick={() => install(major)} />
        {/each}
        <McButton label="Done" w={152} onclick={() => go("general")} />
      </div>
    {:else if section === "storage"}
      <div class="row">
        <McButton label="Open Data Folder" w={150} onclick={() => api.openAppData().catch((e) => app.error("Couldn't Open Folder", e))} />
        <McButton
          label="Move Data..."
          w={150}
          disabled={migrating || !!app.overview.active}
          tip={app.overview.active ? "Stop the running server first." : null}
          onclick={moveStorage}
        />
      </div>
      <McButton label="Done" w={200} onclick={() => go("general")} />
    {:else if section === "textures"}
      <div class="row">
        <McButton label="Use Selected" w={100} disabled={textureBusy || !selectedVersion} onclick={useVersion} />
        <McButton label="Rescan" w={100} disabled={textureBusy} onclick={() => api.textureVersions().then((value) => (versions = value))} />
        <McButton label="From Mojang..." w={100} disabled={textureBusy} onclick={downloadTextures} />
      </div>
      <McButton label="Done" w={200} onclick={() => go("general")} />
    {:else if section === "about"}
      <div class="row">
        <McButton label="Open Data Folder" w={150} onclick={() => api.openAppData().catch((e) => app.error("Couldn't Open Folder", e))} />
        <McButton label="Done" w={150} onclick={() => go("general")} />
      </div>
    {:else}
      <McButton label="Done" w={200} onclick={() => app.navigate({ name: "home" })} />
    {/if}
  {/snippet}
</Screen>

<style>
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: calc(var(--u) * 8) 0;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(2, calc(var(--u) * 150));
    justify-content: center;
    gap: calc(var(--u) * 4) calc(var(--u) * 10);
  }
  .gap-top {
    margin-top: calc(var(--u) * 14);
  }
  .list {
    width: calc(var(--u) * 270);
    max-width: calc(100% - var(--u) * 12);
    margin: 0 auto;
    display: flex;
    flex-direction: column;
  }
  .item {
    display: flex;
    align-items: center;
    gap: calc(var(--u) * 4);
    min-height: calc(var(--u) * 36);
    padding: calc(var(--u) * 2);
    background: transparent;
    border: 0;
    color: #fff;
    text-align: left;
    cursor: pointer;
  }
  .item:hover:not(.selected) {
    background: rgba(255, 255, 255, 0.05);
  }
  .item-text {
    display: flex;
    flex-direction: column;
    gap: var(--u);
    min-width: 0;
    flex: 1;
  }
  .item-text > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .empty {
    text-align: center;
    padding: calc(var(--u) * 10);
    margin: 0;
  }
  .detail {
    width: calc(var(--u) * 270);
    max-width: calc(100% - var(--u) * 12);
    margin: calc(var(--u) * 6) auto 0;
    color: #808080;
    word-break: break-all;
  }
  .detail-text {
    width: calc(var(--u) * 270);
    max-width: calc(100% - var(--u) * 12);
    margin: calc(var(--u) * 4) auto 0;
  }
  .center-text {
    text-align: center;
  }
  .rows {
    width: calc(var(--u) * 240);
    max-width: calc(100% - var(--u) * 12);
    margin: 0 auto calc(var(--u) * 10);
    display: flex;
    flex-direction: column;
  }
  .stat-row {
    min-height: calc(var(--u) * 12);
    align-items: center;
  }
  .progress {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: calc(var(--u) * 4);
    margin-top: calc(var(--u) * 8);
  }
  .about {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: calc(var(--u) * 3);
    margin-bottom: calc(var(--u) * 10);
  }
  .about p {
    margin: 0;
  }
  .about-logo {
    width: calc(var(--u) * 48);
    height: calc(var(--u) * 48);
  }
  .row {
    display: flex;
    gap: calc(var(--u) * 4);
  }
</style>
