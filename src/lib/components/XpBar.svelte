<script lang="ts">
  interface Props {
    value: number;
    indeterminate?: boolean;
  }

  let { value, indeterminate = false }: Props = $props();
  const clamped = $derived(Math.max(0, Math.min(1, value)));
</script>

<div
  class="xp"
  class:indeterminate
  role="progressbar"
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={Math.round(clamped * 100)}
  style="--clip: {indeterminate ? 0 : (1 - clamped) * 100}%"
>
  <div class="layer bg"></div>
  <div class="layer fill"></div>
</div>

<style>
  .xp {
    position: relative;
    width: calc(var(--u) * 182);
    max-width: 100%;
    height: calc(var(--u) * 5);
    flex: none;
  }
  .layer {
    position: absolute;
    inset: 0;
  }
  .bg {
    background: #1e1e1e;
    border: var(--u) solid #000;
  }
  .fill {
    background: #80ff20;
    border: var(--u) solid #000;
    clip-path: inset(0 var(--clip) 0 0);
    transition: clip-path 150ms linear;
  }
  :global(html.tex) .bg {
    border: 0;
    background: var(--t-xp-bg) 0 0 / 100% 100% no-repeat;
  }
  :global(html.tex) .fill {
    border: 0;
    background: var(--t-xp-progress) 0 0 / 100% 100% no-repeat;
  }
  .indeterminate .fill {
    animation: pulse 1s ease-in-out infinite alternate;
  }
  @keyframes pulse {
    from {
      opacity: 0.25;
    }
    to {
      opacity: 1;
    }
  }
</style>
