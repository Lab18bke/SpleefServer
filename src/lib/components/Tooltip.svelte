<script lang="ts">
  import { tooltipState } from "../tooltip.svelte";
  import { app } from "../app.svelte";

  $effect(() => {
    void app.modals.length;
    void app.route;
    tooltipState.hide();
  });

  let box: HTMLDivElement | undefined = $state();
  let left = $state(0);
  let top = $state(0);

  $effect(() => {
    const text = tooltipState.text;
    const x = tooltipState.x;
    const y = tooltipState.y;
    if (!text || !box) return;
    const width = box.offsetWidth;
    const height = box.offsetHeight;
    left = x + 14 + width > innerWidth ? Math.max(4, x - width - 10) : x + 14;
    top = y - 18 + height > innerHeight ? Math.max(4, innerHeight - height - 4) : Math.max(4, y - 18);
  });
</script>

{#if tooltipState.text}
  <div class="tip mc" bind:this={box} style:left="{left}px" style:top="{top}px">{tooltipState.text}</div>
{/if}

<style>
  .tip {
    position: fixed;
    z-index: 1000;
    max-width: calc(var(--u) * 170);
    padding: calc(var(--u) * 4) calc(var(--u) * 4) calc(var(--u) * 3);
    color: #fff;
    background: rgba(16, 0, 16, 0.94);
    border: var(--u) solid transparent;
    border-image: linear-gradient(#5000ff, #28007f) 1;
    outline: var(--u) solid rgba(16, 0, 16, 0.94);
    pointer-events: none;
    white-space: pre-line;
  }
</style>
