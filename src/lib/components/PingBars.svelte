<script lang="ts">
  import { textures } from "../textures.svelte";
  import type { ServerStatus } from "../types";

  interface Props {
    status: ServerStatus;
    latency: number | null;
  }

  let { status, latency }: Props = $props();
  let frame = $state(1);

  $effect(() => {
    if (status !== "starting" && status !== "recovering" && status !== "stopping") return;
    const timer = setInterval(() => {
      frame = (frame % 8) + 1;
    }, 100);
    return () => clearInterval(timer);
  });

  const bars = $derived(
    latency === null ? 0 : latency < 150 ? 5 : latency < 300 ? 4 : latency < 600 ? 3 : latency < 1000 ? 2 : 1,
  );
  const animated = $derived(status === "starting" || status === "recovering" || status === "stopping");
  const sprite = $derived.by(() => {
    if (animated) {
      const index = frame > 5 ? 10 - frame : frame;
      return `gui/sprites/server_list/pinging_${Math.max(1, index)}.png`;
    }
    if (status === "running" && bars > 0) return `gui/sprites/server_list/ping_${bars}.png`;
    if (status === "crashed" || status === "error") return "gui/sprites/server_list/incompatible.png";
    return "gui/sprites/server_list/unreachable.png";
  });
  const url = $derived(textures.url(sprite));
  const label = $derived(
    animated ? "Pinging…" : status === "running" && latency !== null ? `${latency} ms` : status === "running" ? "Online" : "Offline",
  );
</script>

<span class="ping" title={label}>
  {#if url}
    <img src={url} alt={label} />
  {:else}
    <span class="fallback" class:on={status === "running"}>
      {#each [1, 2, 3, 4, 5] as level (level)}
        <i style:height="{level * 3}px" class:lit={status === "running" ? level <= Math.max(bars, 1) : animated && level === frame % 5 + 1}></i>
      {/each}
    </span>
  {/if}
</span>

<style>
  .ping {
    display: inline-flex;
    width: calc(var(--u) * 10);
    height: calc(var(--u) * 8);
    align-items: flex-end;
  }
  img {
    width: calc(var(--u) * 10);
    height: calc(var(--u) * 8);
  }
  .fallback {
    display: flex;
    gap: 1px;
    align-items: flex-end;
    height: 16px;
  }
  i {
    width: 3px;
    background: #3a3a3a;
  }
  i.lit {
    background: var(--mc-green);
  }
</style>
