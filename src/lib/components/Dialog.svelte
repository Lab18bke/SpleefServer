<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    width?: number;
    onclose?: () => void;
    children: Snippet;
    actions?: Snippet;
  }

  let { title, width = 250, onclose, children, actions }: Props = $props();
  let panel: HTMLDivElement | undefined = $state();

  $effect(() => {
    if (!panel) return;
    const preferred = panel.querySelector<HTMLElement>("input, .actions button:last-child");
    preferred?.focus();
  });

  function keydown(event: KeyboardEvent) {
    if (event.key === "Escape" && onclose) {
      event.preventDefault();
      event.stopPropagation();
      onclose();
    }
    if (event.key === "Tab" && panel) {
      const focusable = Array.from(panel.querySelectorAll<HTMLElement>("button, input, [tabindex='0']"));
      if (focusable.length === 0) return;
      const first = focusable[0]!;
      const last = focusable[focusable.length - 1]!;
      if (event.shiftKey && document.activeElement === first) {
        last.focus();
        event.preventDefault();
      } else if (!event.shiftKey && document.activeElement === last) {
        first.focus();
        event.preventDefault();
      }
    }
  }
</script>

<div class="veil fade-in" role="presentation" onkeydown={keydown}>
  <div class="panel" bind:this={panel} role="dialog" aria-modal="true" aria-label={title} style:width="calc(var(--u) * {width})">
    <h2 class="mc-title">{title}</h2>
    <div class="content mc">{@render children()}</div>
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </div>
</div>

<style>
  .veil {
    position: fixed;
    inset: var(--titlebar) 0 0 0;
    z-index: 300;
    display: grid;
    place-items: center;
    background: rgba(0, 0, 0, 0.6);
  }
  .panel {
    max-width: calc(100vw - var(--u) * 20);
    max-height: calc(100vh - var(--titlebar) - var(--u) * 20);
    display: flex;
    flex-direction: column;
    padding: calc(var(--u) * 8);
    background: #262626;
    border: var(--u) solid #000;
    box-shadow: inset 0 0 0 var(--u) #a0a0a0, inset 0 0 0 calc(var(--u) * 2) #3f3f3f;
  }
  :global(html.tex) .panel {
    background: none;
    box-shadow: none;
    border: calc(var(--u) * 6) solid transparent;
    border-image: var(--t-popup) 6 fill / calc(var(--u) * 6) repeat;
    image-rendering: pixelated;
    padding: calc(var(--u) * 4) calc(var(--u) * 4) calc(var(--u) * 3);
  }
  h2 {
    margin: 0 0 calc(var(--u) * 8);
    text-align: center;
  }
  .content {
    overflow-y: auto;
    color: #fff;
    user-select: text;
  }
  .content :global(p) {
    margin: 0 0 calc(var(--u) * 5);
  }
  .actions {
    display: flex;
    justify-content: center;
    gap: calc(var(--u) * 4);
    margin-top: calc(var(--u) * 6);
    flex-wrap: wrap;
  }
</style>
