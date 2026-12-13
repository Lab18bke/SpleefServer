<script lang="ts" generics="T extends string">
  import { app } from "../app.svelte";

  interface Props {
    tabs: { id: T; label: string }[];
    active: T;
    onselect: (id: T) => void;
  }

  let { tabs, active, onselect }: Props = $props();
</script>

<div class="bar" role="tablist">
  {#each tabs as tab (tab.id)}
    <button
      role="tab"
      class="tab mc"
      class:selected={tab.id === active}
      aria-selected={tab.id === active}
      onclick={() => {
        if (tab.id !== active) app.click();
        onselect(tab.id);
      }}
    >
      {tab.label}
    </button>
  {/each}
</div>

<style>
  .bar {
    display: flex;
    justify-content: center;
    align-items: flex-end;
    height: 100%;
  }
  .tab {
    width: calc(var(--u) * 70);
    height: calc(var(--u) * 24);
    padding-top: calc(var(--u) * 2);
    color: #a0a0a0;
    cursor: pointer;
    background: #3b3b3b;
    border: var(--u) solid #000;
    border-bottom: 0;
    box-shadow: inset var(--u) var(--u) 0 #5f5f5f;
  }
  .tab:hover {
    color: #fff;
  }
  .tab.selected {
    background: #6b6b6b;
    color: #fff;
  }
  :global(html.tex) .tab {
    background: none;
    box-shadow: none;
    border: calc(var(--u) * 2) solid transparent;
    border-bottom: 0;
    border-image-source: var(--t-tab);
    border-image-slice: 2 2 0 2 fill;
    border-image-width: calc(var(--u) * 2) calc(var(--u) * 2) 0 calc(var(--u) * 2);
    border-image-repeat: repeat;
    image-rendering: pixelated;
  }
  :global(html.tex) .tab:hover {
    border-image-source: var(--t-tab-hover);
  }
  :global(html.tex) .tab.selected {
    border-image-source: var(--t-tab-selected);
  }
  :global(html.tex) .tab.selected:hover {
    border-image-source: var(--t-tab-selected-hover);
  }
</style>
