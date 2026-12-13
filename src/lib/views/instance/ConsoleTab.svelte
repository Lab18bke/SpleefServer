<script lang="ts">
  import { tick } from "svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { app } from "../../app.svelte";
  import { api } from "../../api";
  import { formatTime, stripFormatting } from "../../format";
  import type { ConsoleLine, Instance } from "../../types";
  import McButton from "../../components/McButton.svelte";
  import McToggle from "../../components/McToggle.svelte";
  import Formatted from "../../components/Formatted.svelte";

  interface Props {
    instance: Instance;
  }

  let { instance }: Props = $props();
  let scroller: HTMLDivElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  let command = $state("");
  let autoScroll = $state(true);
  let history: string[] = [];
  let historyIndex = -1;
  let clearedBefore = $state(0);

  const live = $derived(app.overview.active?.instanceId === instance.id ? app.overview.active : null);
  const status = $derived(app.statusOf(instance.id));
  const lines = $derived((app.consoles[instance.id] ?? []).filter((line) => line.seq > clearedBefore));
  const canSend = $derived(!!live && live.consoleAvailable && status !== "stopping");
  const showTimes = $derived(app.settings.consoleTimestamps);

  $effect(() => {
    void api.console(instance.id).then((initial) => {
      const current = app.consoles[instance.id] ?? [];
      const known = new Set(current.map((line) => line.seq));
      const merged = initial.filter((line) => !known.has(line.seq)).concat(current).sort((a, b) => a.seq - b.seq);
      app.consoles = { ...app.consoles, [instance.id]: merged };
    });
  });

  $effect(() => {
    if (canSend) input?.focus();
  });

  $effect(() => {
    void lines.length;
    if (autoScroll) void tick().then(() => scroller?.scrollTo({ top: scroller.scrollHeight }));
  });

  function onWheel(event: WheelEvent) {
    if (event.deltaY < 0 && autoScroll) autoScroll = false;
  }

  function levelOf(line: ConsoleLine): string {
    if (line.stream === "system") return "system";
    if (line.stream === "input") return "input";
    const head = line.text.slice(0, 80);
    if (/\b(ERROR|SEVERE|FATAL)\b/.test(head) || /^\s*(Caused by|at |Exception)/.test(line.text)) return "error";
    if (/\bWARN(ING)?\b/.test(head)) return "warn";
    if (line.stream === "stderr") return "stderr";
    return "info";
  }

  async function send() {
    const text = command.trim();
    if (!text || !canSend) return;
    try {
      await api.sendCommand(instance.id, text);
      if (history[history.length - 1] !== text) history.push(text);
      if (history.length > 100) history.shift();
      historyIndex = -1;
      command = "";
      autoScroll = true;
    } catch (error) {
      app.error("Command Not Sent", error);
    }
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      void send();
    } else if (event.key === "ArrowUp" && history.length) {
      event.preventDefault();
      historyIndex = historyIndex < 0 ? history.length - 1 : Math.max(0, historyIndex - 1);
      command = history[historyIndex] ?? "";
    } else if (event.key === "ArrowDown" && historyIndex >= 0) {
      event.preventDefault();
      historyIndex = historyIndex + 1 >= history.length ? -1 : historyIndex + 1;
      command = historyIndex < 0 ? "" : (history[historyIndex] ?? "");
    }
  }

  async function copyAll() {
    const text = lines
      .map((line) => `${showTimes ? `[${formatTime(line.timestampMs)}] ` : ""}${line.stream === "input" ? "> " : ""}${stripFormatting(line.text)}`)
      .join("\r\n");
    try {
      await writeText(text);
      app.toast("info", "Copied", `${lines.length} console lines copied.`, "item/paper.png");
    } catch (error) {
      app.error("Couldn't Copy", error);
    }
  }

  function clearView() {
    const all = app.consoles[instance.id];
    if (all && all.length) clearedBefore = all[all.length - 1]!.seq;
    void api.clearConsole(instance.id);
  }
</script>

<div class="console">
  <div class="toolbar">
    <span class="mc state">
      {#if live}
        <span class={live.consoleAvailable ? "c-green" : "c-gold"}>{live.consoleAvailable ? "Connected" : "Console disconnected"}</span>
        {#if live.historyTruncated}<span class="c-dark"> - older lines trimmed</span>{/if}
      {:else}
        <span class="c-gray">Not running</span>
      {/if}
    </span>
    <div class="tools">
      <McToggle label="Times" value={showTimes} w={70} onchange={(value) => app.saveSettings({ consoleTimestamps: value })} />
      <McToggle
        label="Auto-scroll"
        value={autoScroll}
        w={100}
        onchange={(value) => {
          autoScroll = value;
          if (value) scroller?.scrollTo({ top: scroller.scrollHeight });
        }}
      />
      <McButton label="Copy" w={50} disabled={!lines.length} onclick={copyAll} />
      <McButton label="Clear" w={50} disabled={!lines.length} onclick={clearView} />
    </div>
  </div>

  <div class="output selectable" bind:this={scroller} onwheel={onWheel}>
    {#if lines.length === 0}
      <p class="mc c-dark empty">{live ? "Waiting for output…" : "Server output appears here when it runs."}</p>
    {/if}
    {#each lines as line (line.seq)}
      <div class="line {levelOf(line)}">
        {#if showTimes}<span class="time">{formatTime(line.timestampMs)}</span>{/if}
        {#if line.stream === "input"}<span class="prompt">&gt;</span>{/if}
        <span class="text"><Formatted text={line.text} /></span>
      </div>
    {/each}
  </div>

  <div class="chat" class:disabled={!canSend}>
    <input
      bind:this={input}
      bind:value={command}
      class="mc"
      onkeydown={keydown}
      disabled={!canSend}
      spellcheck="false"
      autocomplete="off"
      placeholder={canSend ? "Type a command, e.g. list or say Hello, then press Enter" : live ? "Console unavailable" : "Start the server to send commands"}
    />
  </div>
</div>

<style>
  .console {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    gap: calc(var(--u) * 4);
    padding: calc(var(--u) * 6) calc(var(--u) * 8) calc(var(--u) * 6);
  }
  .toolbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: calc(var(--u) * 6);
  }
  .state {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tools {
    display: flex;
    gap: calc(var(--u) * 3);
  }
  .output {
    overflow-y: auto;
    overflow-x: hidden;
    background: rgba(0, 0, 0, 0.6);
    padding: calc(var(--u) * 2) 0;
    font-family: var(--font-mono);
    font-size: 12.5px;
    line-height: 18px;
    -webkit-font-smoothing: antialiased;
  }
  .empty {
    margin: 0;
    padding: calc(var(--u) * 10);
    text-align: center;
    font-family: var(--font-mc);
  }
  .line {
    display: flex;
    gap: 10px;
    padding: 0 calc(var(--u) * 4);
    color: #e8e8e8;
    content-visibility: auto;
    contain-intrinsic-size: auto 18px;
  }
  .line:hover {
    background: rgba(255, 255, 255, 0.05);
  }
  .time {
    flex: none;
    color: #6e6e6e;
  }
  .text {
    white-space: pre-wrap;
    word-break: break-word;
    min-width: 0;
  }
  .warn .text {
    color: #ffff55;
  }
  .error .text {
    color: #ff5555;
  }
  .stderr .text {
    color: #ff9c9c;
  }
  .system .text {
    color: #55ffff;
  }
  .input .text {
    color: #a0a0a0;
  }
  .prompt {
    flex: none;
    color: #55ff55;
  }
  .chat {
    height: calc(var(--u) * 14);
    background: rgba(0, 0, 0, 0.6);
    display: flex;
  }
  .chat:focus-within {
    box-shadow: inset 0 0 0 var(--u) rgba(255, 255, 255, 0.35);
  }
  .chat.disabled {
    opacity: 0.6;
  }
  .chat input {
    flex: 1;
    height: 100%;
    padding: 0 calc(var(--u) * 3);
    background: transparent;
    border: 0;
    outline: none;
    color: #fff;
    caret-color: #fff;
    user-select: text;
  }
  .chat input::placeholder {
    color: #707070;
    text-shadow: none;
  }
</style>
