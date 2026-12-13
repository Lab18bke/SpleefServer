<script lang="ts">
  import { untrack } from "svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { ChevronUp, ChevronDown, X } from "@lucide/svelte";
  import { app } from "../../app.svelte";
  import { api, toAppError } from "../../api";
  import { formatMegabytes } from "../../format";
  import type { ArgumentTest, Instance, LaunchPreview, RuntimeView, Suitability } from "../../types";
  import McButton from "../../components/McButton.svelte";
  import McSlider from "../../components/McSlider.svelte";

  interface Props {
    instance: Instance;
  }

  let { instance }: Props = $props();

  const totalMb = Math.max(1024, Math.floor(app.memory.totalBytes / 1_048_576));
  const sliderMax = Math.max(1024, Math.floor(totalMb / 512) * 512);

  let runtimes = $state<RuntimeView[]>([]);
  let preview = $state<LaunchPreview | null>(null);
  const initial = untrack(() => instance);
  let mode = $state(initial.runtimeMode);
  let manualMajor = $state<number | null>(initial.runtimeMajor);
  let minRam = $state(initial.minRamMb);
  let maxRam = $state(initial.maxRamMb);
  let jvmArgs = $state<string[]>([...initial.jvmArgs]);
  let preset = $state(initial.jvmPreset);
  let serverArgs = $state<string[]>([...initial.serverArgs]);
  let saving = $state(false);
  let testing = $state(false);
  let testResult = $state<ArgumentTest | null>(null);
  let error = $state<string | null>(null);

  const dirty = $derived(
    mode !== instance.runtimeMode ||
      (mode === "manual" && manualMajor !== instance.runtimeMajor) ||
      minRam !== instance.minRamMb ||
      maxRam !== instance.maxRamMb ||
      preset !== instance.jvmPreset ||
      JSON.stringify(jvmArgs) !== JSON.stringify(instance.jvmArgs) ||
      JSON.stringify(serverArgs) !== JSON.stringify(instance.serverArgs),
  );
  const selectedMajor = $derived(mode === "manual" && manualMajor ? manualMajor : instance.effectiveRuntime);
  const memoryError = $derived(minRam > maxRam ? "Minimum memory can't be larger than maximum memory." : null);

  function suitability(major: number): Suitability {
    const requirement = instance.requirement;
    if (major < requirement.minimum) return "tooOld";
    if (requirement.maximum !== null && major > requirement.maximum) return "tooNew";
    if (major === requirement.recommended) return "recommended";
    if (requirement.compatible.includes(major)) return "compatible";
    return "unverified";
  }

  const SUITABILITY_TEXT: Record<Suitability, string> = {
    recommended: "Recommended",
    compatible: "Compatible",
    unverified: "Unverified",
    tooOld: "Too old",
    tooNew: "Not supported",
  };

  const TONE: Record<Suitability, string> = {
    recommended: "c-green",
    compatible: "c-aqua",
    unverified: "c-gold",
    tooOld: "c-red",
    tooNew: "c-red",
  };

  const warning = $derived.by(() => {
    if (mode !== "manual" || !manualMajor) return null;
    const verdict = suitability(manualMajor);
    if (verdict === "tooOld") return `Java ${manualMajor} is older than the minimum Java ${instance.requirement.minimum} this server needs. It will fail to start.`;
    if (verdict === "tooNew") return `This server software only supports up to Java ${instance.requirement.maximum}. Java ${manualMajor} is likely to crash it.`;
    if (verdict === "unverified") return `Java ${manualMajor} hasn't been verified with this server. Java ${instance.requirement.recommended} is recommended.`;
    return null;
  });

  async function refresh() {
    try {
      runtimes = await api.runtimes();
      preview = await api.preview(instance.id);
    } catch (e) {
      error = toAppError(e).message;
    }
  }

  $effect(() => {
    void refresh();
    app.setDirtyGuard(async () => {
      if (!dirty) return true;
      return app.confirm({ title: "Unsaved startup changes", message: "Discard your changes to the startup configuration?", confirmLabel: "Discard", danger: true });
    });
    return () => app.setDirtyGuard(null);
  });

  async function applyPreset(name: "default" | "paper") {
    try {
      jvmArgs = await api.jvmPreset(name, selectedMajor, maxRam);
      preset = name;
      testResult = null;
    } catch (e) {
      app.error("Couldn't load the preset", e);
    }
  }

  function editArgs(list: "jvm" | "server", index: number, value: string) {
    if (list === "jvm") {
      jvmArgs = jvmArgs.map((arg, i) => (i === index ? value : arg));
      preset = "custom";
    } else {
      serverArgs = serverArgs.map((arg, i) => (i === index ? value : arg));
    }
  }

  function move(list: "jvm" | "server", index: number, offset: number) {
    const source = list === "jvm" ? [...jvmArgs] : [...serverArgs];
    const target = index + offset;
    if (target < 0 || target >= source.length) return;
    [source[index], source[target]] = [source[target]!, source[index]!];
    if (list === "jvm") {
      jvmArgs = source;
      preset = "custom";
    } else serverArgs = source;
  }

  function removeArg(list: "jvm" | "server", index: number) {
    if (list === "jvm") {
      jvmArgs = jvmArgs.filter((_, i) => i !== index);
      preset = "custom";
    } else serverArgs = serverArgs.filter((_, i) => i !== index);
  }

  function addArg(list: "jvm" | "server") {
    if (list === "jvm") {
      jvmArgs = [...jvmArgs, "-XX:"];
      preset = "custom";
    } else serverArgs = [...serverArgs, ""];
  }

  async function test() {
    testing = true;
    testResult = null;
    try {
      testResult = await api.testJvmArgs(selectedMajor, jvmArgs.map((arg) => arg.trim()).filter(Boolean));
    } catch (e) {
      testResult = { ok: false, output: toAppError(e).message };
    } finally {
      testing = false;
    }
  }

  async function save() {
    if (memoryError) return;
    saving = true;
    error = null;
    try {
      await api.updateStartup(instance.id, {
        runtimeMode: mode,
        runtimeMajor: mode === "manual" ? manualMajor : null,
        minRamMb: minRam,
        maxRamMb: maxRam,
        jvmArgs: jvmArgs.map((arg) => arg.trim()),
        jvmPreset: preset,
        serverArgs: serverArgs.map((arg) => arg.trim()),
      });
      await app.refreshInstance(instance.id);
      preview = await api.preview(instance.id);
      app.toast("success", "Startup saved", app.overview.active?.instanceId === instance.id ? "Changes apply the next time the server starts." : "The new configuration will be used on the next start.", "item/writable_book.png");
    } catch (e) {
      error = toAppError(e).message;
    } finally {
      saving = false;
    }
  }

  function revert() {
    mode = instance.runtimeMode;
    manualMajor = instance.runtimeMajor;
    minRam = instance.minRamMb;
    maxRam = instance.maxRamMb;
    jvmArgs = [...instance.jvmArgs];
    preset = instance.jvmPreset;
    serverArgs = [...instance.serverArgs];
    testResult = null;
    error = null;
  }

  async function copyCommand() {
    if (!preview) return;
    await writeText(preview.display);
    app.toast("info", "Copied", "Startup command copied.", "item/paper.png");
  }
</script>

<div class="startup">
  <div class="scroll">
    <div class="column">
      <h3 class="mc panel-heading">Java Runtime</h3>
      <div class="choices">
        <button class="entry choice focused" class:selected={mode === "auto"} onclick={() => (mode = "auto")}>
          <span class="mc choice-name">Automatic</span>
          <span class="mc c-gray choice-detail">Java {instance.effectiveRuntime} for {instance.detection.softwareName} {instance.detection.minecraftVersion ?? ""}</span>
          <span class="mc c-green choice-tag">Recommended</span>
        </button>
        {#each runtimes as runtime (runtime.major)}
          {@const verdict = suitability(runtime.major)}
          <button
            class="entry choice focused"
            class:selected={mode === "manual" && manualMajor === runtime.major}
            onclick={() => {
              mode = "manual";
              manualMajor = runtime.major;
            }}
          >
            <span class="mc choice-name">Java {runtime.major}</span>
            <span class="mc c-gray choice-detail">{runtime.distribution} {runtime.version}</span>
            <span class="mc choice-tag {TONE[verdict]}">{SUITABILITY_TEXT[verdict]}</span>
          </button>
        {/each}
      </div>
      {#if warning}<p class="mc c-gold note">{warning}</p>{/if}
      {#if preview?.runtime}
        <p class="mono path">{preview.runtime.javaPath}</p>
      {:else if preview?.missingRuntime}
        <div class="center">
          <span class="mc c-gold">Java {preview.missingRuntime} isn't installed.</span>
          <McButton
            label="Download Java {preview.missingRuntime}"
            w={130}
            onclick={async () => {
              if (preview?.missingRuntime && (await app.requestRuntime(preview.missingRuntime, `Java ${preview.missingRuntime} is required for this server, but it isn't installed yet.`, false))) {
                await app.refreshInstance(instance.id);
                await refresh();
              }
            }}
          />
        </div>
      {/if}

      <h3 class="mc panel-heading">Memory</h3>
      <div class="pair">
        <McSlider label="Min (-Xms)" bind:value={minRam} min={512} max={sliderMax} step={256} format={formatMegabytes} w={150} />
        <McSlider label="Max (-Xmx)" bind:value={maxRam} min={512} max={sliderMax} step={256} format={formatMegabytes} w={150} />
      </div>
      <p class="mc note {memoryError ? 'c-red' : 'c-gray'}">{memoryError ?? `This PC has ${formatMegabytes(totalMb)} of RAM.`}</p>

      <h3 class="mc panel-heading">Server JAR</h3>
      <p class="mc note center-text">server.jar <span class="c-gray">(managed by SpleefServer, originally {instance.originalJarName})</span></p>

      <h3 class="mc panel-heading">JVM Arguments</h3>
      <div class="pair">
        <McButton label="Use Default" w={150} onclick={() => applyPreset("default")} />
        <McButton label="Use Paper/Purpur Flags" w={150} onclick={() => applyPreset("paper")} />
      </div>
      <p class="mc note center-text c-gray">
        Preset: <span class="c-yellow">{preset === "paper" ? "Paper/Purpur Flags" : preset === "default" ? "Default" : "Custom"}</span>
        {#if preset === "paper"} - G1 tuning adjusted for Java {selectedMajor}; options Java removed are left out.{/if}
      </p>
      <div class="args">
        {#each jvmArgs as arg, index (index)}
          <div class="arg">
            <span class="box"><input class="mono" value={arg} spellcheck="false" oninput={(event) => editArgs("jvm", index, event.currentTarget.value)} /></span>
            <McButton label="Move up" square icon={ChevronUp} disabled={index === 0} onclick={() => move("jvm", index, -1)} />
            <McButton label="Move down" square icon={ChevronDown} disabled={index === jvmArgs.length - 1} onclick={() => move("jvm", index, 1)} />
            <McButton label="Remove" square sprite="gui/sprites/widget/cross_button.png" icon={X} onclick={() => removeArg("jvm", index)} />
          </div>
        {:else}
          <p class="mc c-dark note center-text">No extra JVM arguments.</p>
        {/each}
      </div>
      <div class="pair">
        <McButton label="Add Argument" w={150} onclick={() => addArg("jvm")} />
        <McButton
          label={testing ? "Testing…" : `Test with Java ${selectedMajor}`}
          w={150}
          disabled={testing || !runtimes.some((r) => r.major === selectedMajor)}
          onclick={test}
        />
      </div>
      {#if testResult}
        <pre class="mono out" class:ok={testResult.ok}>{testResult.ok ? "Java accepted these arguments." : "Java rejected these arguments."}

{testResult.output}</pre>
      {/if}

      <h3 class="mc panel-heading">Server Arguments</h3>
      <div class="args">
        {#each serverArgs as arg, index (index)}
          <div class="arg">
            <span class="box"><input class="mono" value={arg} spellcheck="false" oninput={(event) => editArgs("server", index, event.currentTarget.value)} /></span>
            <McButton label="Move up" square icon={ChevronUp} disabled={index === 0} onclick={() => move("server", index, -1)} />
            <McButton label="Move down" square icon={ChevronDown} disabled={index === serverArgs.length - 1} onclick={() => move("server", index, 1)} />
            <McButton label="Remove" square sprite="gui/sprites/widget/cross_button.png" icon={X} onclick={() => removeArg("server", index)} />
          </div>
        {:else}
          <p class="mc c-dark note center-text">No server arguments.</p>
        {/each}
      </div>
      <div class="pair">
        <McButton label="Add Argument" w={150} onclick={() => addArg("server")} />
      </div>

      <h3 class="mc panel-heading">Command Preview</h3>
      {#if dirty}<p class="mc c-gold note center-text">Unsaved changes. The preview shows what will actually launch.</p>{/if}
      {#if preview}
        <pre class="mono out selectable">{preview.display}</pre>
        <p class="mc c-dark note">Runs in {preview.workingDirectory} without a shell.</p>
        <div class="pair"><McButton label="Copy Command" w={150} onclick={copyCommand} /></div>
      {/if}
    </div>
  </div>

  <div class="savebar">
    {#if error}<span class="mc c-red err">{error}</span>{/if}
    <McButton label="Revert" w={100} disabled={!dirty || saving} onclick={revert} />
    <McButton label={saving ? "Saving…" : "Save Changes"} w={100} disabled={!dirty || saving || !!memoryError} onclick={save} />
  </div>
</div>

<style>
  .startup {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
  }
  .scroll {
    overflow-y: auto;
  }
  .column {
    width: calc(var(--u) * 310);
    max-width: calc(100% - var(--u) * 12);
    margin: 0 auto;
    padding-bottom: calc(var(--u) * 10);
  }
  .choices {
    display: flex;
    flex-direction: column;
  }
  .choice {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: calc(var(--u) * 6);
    min-height: calc(var(--u) * 16);
    padding: 0 calc(var(--u) * 4);
    background: transparent;
    border: 0;
    color: #fff;
    cursor: pointer;
    text-align: left;
  }
  .choice:hover:not(.selected) {
    background: rgba(255, 255, 255, 0.06);
  }
  .choice-detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .note {
    margin: calc(var(--u) * 3) 0 0;
  }
  .center-text {
    text-align: center;
  }
  .center {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: calc(var(--u) * 6);
    margin-top: calc(var(--u) * 4);
  }
  .path {
    margin: calc(var(--u) * 3) 0 0;
    color: #808080;
    word-break: break-all;
  }
  .pair {
    display: flex;
    justify-content: center;
    gap: calc(var(--u) * 10);
    margin-top: calc(var(--u) * 3);
  }
  .args {
    display: flex;
    flex-direction: column;
    gap: calc(var(--u) * 2);
    margin-top: calc(var(--u) * 4);
  }
  .arg {
    display: flex;
    gap: calc(var(--u) * 2);
  }
  .box {
    flex: 1;
    min-width: 0;
    display: flex;
    height: calc(var(--u) * 20);
    background: #000;
    border: var(--u) solid #a0a0a0;
  }
  .box:focus-within {
    border-color: #fff;
  }
  :global(html.tex) .box {
    background: none;
    border: var(--u) solid transparent;
    border-image: var(--t-text-field) 1 fill / var(--u) repeat;
  }
  :global(html.tex) .box:focus-within {
    border-image-source: var(--t-text-field-focus);
  }
  .box input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: 0;
    outline: none;
    color: #e0e0e0;
    padding: 0 calc(var(--u) * 3);
    user-select: text;
  }
  .out {
    margin: calc(var(--u) * 4) 0 0;
    padding: calc(var(--u) * 4);
    background: rgba(0, 0, 0, 0.6);
    color: #e0e0e0;
    white-space: pre-wrap;
    word-break: break-all;
    max-height: calc(var(--u) * 110);
    overflow: auto;
  }
  .out.ok {
    color: #80ff20;
  }
  .savebar {
    display: flex;
    justify-content: center;
    align-items: center;
    gap: calc(var(--u) * 4);
    padding: calc(var(--u) * 4) 0;
    background: rgba(0, 0, 0, 0.45);
  }
  .err {
    max-width: calc(var(--u) * 200);
  }
</style>
