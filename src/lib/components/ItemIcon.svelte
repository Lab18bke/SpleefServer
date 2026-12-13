<script lang="ts">
  import type { Component } from "svelte";
  import { textures } from "../textures.svelte";

  interface Props {
    path: string;
    size?: number;
    fallback?: Component<{ size?: number }>;
  }

  let { path, size = 16, fallback: Fallback }: Props = $props();
  let failed = $state(false);
  const url = $derived(textures.url(path));
  const dimension = $derived(`calc(var(--u) * ${size})`);

  $effect(() => {
    void url;
    failed = false;
  });
</script>

{#if url && !failed}
  <img src={url} alt="" style:width={dimension} style:height={dimension} onerror={() => (failed = true)} />
{:else}
  <span class="fb" style:width={dimension} style:height={dimension}>{#if Fallback}<Fallback size={size * 1.25} />{/if}</span>
{/if}

<style>
  img {
    flex: none;
    image-rendering: pixelated;
  }
  .fb {
    flex: none;
    display: inline-grid;
    place-items: center;
    color: var(--c-gray);
  }
</style>
