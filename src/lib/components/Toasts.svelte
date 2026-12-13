<script lang="ts">
  import { app } from "../app.svelte";
  import ItemIcon from "./ItemIcon.svelte";
  import { Info, CircleCheck, TriangleAlert, CircleX } from "@lucide/svelte";

  const TITLE_COLORS = { info: "#ffffff", success: "#ffff00", warning: "#ffaa00", error: "#ff5555" } as const;
  const FALLBACKS = { info: Info, success: CircleCheck, warning: TriangleAlert, error: CircleX } as const;
</script>

<div class="stack" aria-live="polite">
  {#each app.toasts as toast (toast.id)}
    <button class="toast" onclick={() => app.dismissToast(toast.id)} aria-label="Dismiss notification">
      <span class="icon"><ItemIcon path={toast.icon} size={16} fallback={FALLBACKS[toast.kind]} /></span>
      <span class="body">
        <span class="mc title" style:color={TITLE_COLORS[toast.kind]}>{toast.title}</span>
        <span class="mc message">{toast.message}</span>
      </span>
    </button>
  {/each}
</div>

<style>
  .stack {
    position: fixed;
    top: var(--titlebar);
    right: 0;
    z-index: 350;
    display: flex;
    flex-direction: column;
    width: calc(var(--u) * 170);
    pointer-events: none;
  }
  .toast {
    pointer-events: auto;
    display: flex;
    gap: calc(var(--u) * 6);
    align-items: flex-start;
    width: 100%;
    min-height: calc(var(--u) * 32);
    padding: calc(var(--u) * 7) calc(var(--u) * 7) calc(var(--u) * 6);
    text-align: left;
    cursor: pointer;
    background: #212121;
    border: var(--u) solid #000;
    box-shadow: inset 0 0 0 var(--u) #5a5a5a;
    animation: slide 250ms ease-out both;
  }
  :global(html.tex) .toast {
    background: none;
    box-shadow: none;
    border: calc(var(--u) * 4) solid transparent;
    border-image: var(--t-toast-advancement) 4 fill / calc(var(--u) * 4) repeat;
    image-rendering: pixelated;
    padding: calc(var(--u) * 3) calc(var(--u) * 3) calc(var(--u) * 2);
  }
  .icon {
    flex: none;
    padding-top: var(--u);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--u);
    min-width: 0;
  }
  .message {
    color: #fff;
    overflow-wrap: anywhere;
  }
  @keyframes slide {
    from {
      transform: translateX(100%);
    }
    to {
      transform: none;
    }
  }
</style>
