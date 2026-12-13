<script lang="ts">
  import type { Component, Snippet } from "svelte";
  import { app } from "../app.svelte";
  import { textures } from "../textures.svelte";
  import { tooltip } from "../tooltip.svelte";

  interface Props {
    label: string;
    w?: number;
    tone?: "default" | "green" | "red";
    disabled?: boolean;
    tip?: string | null;
    sprite?: string;
    icon?: Component<{ size?: number; strokeWidth?: number }>;
    square?: boolean;
    onclick?: (event: MouseEvent) => void;
    children?: Snippet;
  }

  let { label, w, tone = "default", disabled = false, tip = null, sprite, icon: Icon, square = false, onclick, children }: Props = $props();
  const spriteUrl = $derived(sprite ? textures.url(sprite) : null);
  const width = $derived(square ? "calc(var(--u) * 20)" : w ? `calc(var(--u) * ${w})` : undefined);

  function handle(event: MouseEvent) {
    if (disabled) return;
    app.click();
    onclick?.(event);
  }
</script>

<button
  type="button"
  class="mcb mc tone-{tone}"
  class:square
  style:width
  aria-disabled={disabled}
  aria-label={label}
  use:tooltip={tip ?? (square ? label : null)}
  onclick={handle}
>
  {#if square}
    {#if spriteUrl}<img src={spriteUrl} alt="" class="sprite" />{:else if Icon}<span class="glyph"><Icon size={14} strokeWidth={2.75} /></span>{/if}
  {:else if children}
    {@render children()}
  {:else}
    <span class="label">{label}</span>
  {/if}
</button>

<style>
  .mcb {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    height: calc(var(--u) * 20);
    min-width: calc(var(--u) * 20);
    padding: 0 calc(var(--u) * 3);
    color: #fff;
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
    background: #6f6f6f;
    border: calc(var(--u) * 1) solid #000;
    box-shadow: inset var(--u) var(--u) 0 #aaa, inset calc(var(--u) * -1) calc(var(--u) * -2) 0 #4a4a4a;
    outline: none;
  }
  .mcb.square {
    padding: 0;
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mcb:hover:not([aria-disabled="true"]),
  .mcb:focus-visible {
    border-color: #fff;
  }
  .mcb[aria-disabled="true"] {
    color: var(--c-gray);
    cursor: default;
    background: #2c2c2c;
    box-shadow: none;
    border-color: #000;
  }
  .tone-green:not([aria-disabled="true"]) {
    color: var(--c-green);
  }
  .tone-red:not([aria-disabled="true"]) {
    color: var(--c-red);
  }
  .sprite {
    width: calc(var(--u) * 15);
    height: calc(var(--u) * 15);
  }
  .glyph {
    display: inline-flex;
    filter: drop-shadow(var(--u) var(--u) 0 #3f3f3f);
  }
  :global(html.tex) .mcb {
    background: none;
    box-shadow: none;
    border: calc(var(--u) * 3) solid transparent;
    border-image-source: var(--t-button);
    border-image-slice: 3 fill;
    border-image-width: calc(var(--u) * 3);
    border-image-repeat: repeat;
    image-rendering: pixelated;
  }
  :global(html.tex) .mcb:hover:not([aria-disabled="true"]),
  :global(html.tex) .mcb:focus-visible {
    border-image-source: var(--t-button-hover);
  }
  :global(html.tex) .mcb[aria-disabled="true"] {
    border-image-source: var(--t-button-disabled);
  }
</style>
