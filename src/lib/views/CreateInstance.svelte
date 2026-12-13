<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { app } from "../app.svelte";
  import { api, toAppError } from "../api";
  import { formatBytes, formatMegabytes } from "../format";
  import type { CopyProgress, DragPayload, PickedJar } from "../types";
  import Screen from "../components/Screen.svelte";
  import McButton from "../components/McButton.svelte";
  import McField from "../components/McField.svelte";
  import McSlider from "../components/McSlider.svelte";
  import XpBar from "../components/XpBar.svelte";
  import ItemIcon from "../components/ItemIcon.svelte";

  const totalMb = Math.max(1024, Math.floor(app.memory.totalBytes / 1_048_576));
  const sliderMax = Math.max(1024, Math.floor(totalMb / 512) * 512);

  let name = $state("");
  let nameTouched = $state(false);
  let jar = $state<PickedJar | null>(null);
  let minRam = $state(Math.min(app.settings.defaultMinRamMb, sliderMax));
  let maxRam = $state(Math.min(app.settings.defaultMaxRamMb, sliderMax));
  let busy = $state(false);
  let stage = $state("");
  let copied = $state(0);
  let error = $state<string | null>(null);

  const memoryNote = $derived(
    minRam > maxRam
      ? { text: "Minimum memory can't be larger than maximum memory.", tone: "c-red" }
      : maxRam > totalMb * 0.75
        ? { text: `That's most of this PC's ${formatMegabytes(totalMb)} of RAM.`, tone: "c-gold" }
        : { text: `This PC has ${formatMegabytes(totalMb)} of RAM.`, tone: "c-gray" },
  );
  const canCreate = $derived(!!jar && name.trim().length > 0 && minRam <= maxRam && !busy);

  function suggestName(fileName: string) {
    if (nameTouched && name.trim()) return;
    const base = fileName.replace(/\.jar$/i, "").replace(/[-_]+/g, " ").trim();
    name = base ? base.charAt(0).toUpperCase() + base.slice(1) : "My Server";
  }

  function accept(picked: PickedJar) {
    jar = picked;
    error = null;
    suggestName(picked.fileName);
  }

  async function browse() {
    if (busy) return;
    try {
      const picked = await api.pickJar();
      if (picked) accept(picked);
    } catch (e) {
      error = toAppError(e).message;
    }
  }

  $effect(() => {
    const stored = sessionStorage.getItem("spleef.dropToken");
    if (stored) {
      sessionStorage.removeItem("spleef.dropToken");
      void api.describeDroppedJar(stored).then(accept).catch((e) => (error = toAppError(e).message));
    }
    app.dropHandler = (payload: DragPayload) => {
      if (!payload.token || busy) return;
      void api.describeDroppedJar(payload.token).then(accept).catch((e) => (error = toAppError(e).message));
    };
    let unlisten: (() => void) | undefined;
    void listen<CopyProgress>("instance://copy-progress", (event) => {
      if (jar && event.payload.token === jar.token) copied = event.payload.copied;
    }).then((fn) => (unlisten = fn));
    return () => {
      app.dropHandler = null;
      unlisten?.();
    };
  });

  async function create() {
    if (!jar || !canCreate) return;
    busy = true;
    error = null;
    copied = 0;
    stage = "Copying the JAR into a new instance folder…";
    try {
      const instance = await api.createInstance({ name: name.trim(), jarToken: jar.token, minRamMb: minRam, maxRamMb: maxRam });
      stage = "Detecting server software and Java…";
      await app.refreshInstances();
      if (!instance.runtimeInstalled) {
        stage = `Java ${instance.effectiveRuntime} is required…`;
        await app.requestRuntime(instance.effectiveRuntime, `Java ${instance.effectiveRuntime} is required for this server, but it isn't installed yet.`, true);
        await app.refreshInstance(instance.id);
      }
      app.toast(
        "success",
        "Instance Created!",
        `${instance.name}: ${instance.detection.softwareName} ${instance.detection.minecraftVersion ?? "(version unknown)"}`,
        "item/name_tag.png",
      );
      app.route = { name: "instance", id: instance.id, tab: "overview" };
    } catch (e) {
      error = toAppError(e).message;
      busy = false;
    }
  }
</script>

<Screen title="Create Instance">
  <div class="scroll">
    <div class="form">
      <McField label="Instance Name" bind:value={name} maxlength={48} disabled={busy} oninput={() => (nameTouched = true)} />

      <div class="group">
        <span class="mc c-gray">Server JAR</span>
        <button class="jar" class:dragging={!!app.drag} onclick={browse} disabled={busy}>
          <ItemIcon path={jar ? "item/enchanted_book.png" : "item/book.png"} size={16} />
          <span class="jar-text">
            {#if jar}
              <span class="mc jar-name">{jar.fileName}</span>
              <span class="mc c-gray">{formatBytes(jar.size)}, copied as server.jar</span>
            {:else}
              <span class="mc">Choose a server .jar…</span>
              <span class="mc c-gray">or drop one into this window</span>
            {/if}
          </span>
        </button>
      </div>

      <div class="group">
        <McSlider label="Minimum Memory" bind:value={minRam} min={512} max={sliderMax} step={256} format={formatMegabytes} disabled={busy} />
        <McSlider label="Maximum Memory" bind:value={maxRam} min={512} max={sliderMax} step={256} format={formatMegabytes} disabled={busy} />
        <span class="mc {memoryNote.tone}">{memoryNote.text}</span>
      </div>

      <p class="mc c-gray note">
        Works with Paper, Purpur, Spigot, Fabric, Forge, NeoForge, Quilt, Vanilla and other Java server JARs. Your original file is left where it is.
      </p>

      {#if busy}
        <div class="progress">
          <XpBar value={jar && jar.size ? copied / jar.size : 0} indeterminate={!jar || copied >= (jar?.size ?? 0)} />
          <span class="mc c-gray">{stage}</span>
        </div>
      {/if}
      {#if error}<p class="mc c-red note">{error}</p>{/if}
    </div>
  </div>

  {#snippet footer()}
    <div class="row">
      <McButton label={busy ? "Creating…" : "Create Instance"} w={150} disabled={!canCreate} onclick={create} />
      <McButton label="Cancel" w={150} disabled={busy} onclick={() => app.navigate({ name: "home" })} />
    </div>
  {/snippet}
</Screen>

<style>
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .form {
    width: calc(var(--u) * 208);
    max-width: calc(100% - var(--u) * 12);
    margin: 0 auto;
    padding: calc(var(--u) * 12) 0;
    display: flex;
    flex-direction: column;
    gap: calc(var(--u) * 10);
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: calc(var(--u) * 3);
  }
  .jar {
    display: flex;
    align-items: center;
    gap: calc(var(--u) * 5);
    min-height: calc(var(--u) * 28);
    padding: calc(var(--u) * 4) calc(var(--u) * 5);
    text-align: left;
    color: #fff;
    background: #000;
    border: var(--u) solid #a0a0a0;
    cursor: pointer;
  }
  .jar:hover:not(:disabled),
  .jar.dragging {
    border-color: #fff;
  }
  .jar:disabled {
    cursor: default;
  }
  .jar-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .jar-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .note {
    margin: 0;
  }
  .progress {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: calc(var(--u) * 4);
  }
  .row {
    display: flex;
    gap: calc(var(--u) * 8);
  }
</style>
