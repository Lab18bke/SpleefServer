<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title?: string;
    header?: Snippet;
    footer?: Snippet;
    children: Snippet;
    footerRows?: 1 | 2;
    headerHeight?: number;
  }

  let { title, header, footer, children, footerRows = 1, headerHeight = 33 }: Props = $props();
</script>

<section class="screen" style="--footer: calc(var(--u) * {footerRows === 2 ? 56 : 33}); --head: calc(var(--u) * {headerHeight})">
  <header class="head">
    {#if header}{@render header()}{:else if title}<h1 class="mc-title">{title}</h1>{/if}
  </header>
  <div class="body list-surface separated">
    {@render children()}
  </div>
  {#if footer}
    <footer class="foot">{@render footer()}</footer>
  {/if}
</section>

<style>
  .screen {
    height: 100%;
    display: grid;
    grid-template-rows: var(--head) minmax(0, 1fr) auto;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 0;
    position: relative;
  }
  h1 {
    margin: 0;
  }
  .body {
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .foot {
    min-height: var(--footer);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: calc(var(--u) * 4);
    padding: calc(var(--u) * 6) 0;
  }
</style>
