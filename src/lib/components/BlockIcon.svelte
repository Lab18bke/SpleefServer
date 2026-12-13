<script lang="ts">
  import { textures } from "../textures.svelte";
  import { blockFor, colorFor } from "../software";

  interface Props {
    software: string;
    size?: number;
    spin?: boolean;
  }

  let { software, size = 48, spin = false }: Props = $props();
  const faces = $derived(blockFor(software));
  const top = $derived(textures.url(faces.top));
  const side = $derived(textures.url(faces.side));
  const front = $derived(textures.url(faces.front));
  const fallback = $derived(colorFor(software));
</script>

<div class="iso" class:spin style="--s: {size}px; --c: {fallback}">
  <div class="cube">
    <div class="top" style:background-image={top ? `url(${top})` : undefined}></div>
    <div class="left" style:background-image={front ? `url(${front})` : undefined}></div>
    <div class="right" style:background-image={side ? `url(${side})` : undefined}></div>
  </div>
</div>

<style>
  .iso {
    width: var(--s);
    height: var(--s);
    perspective: none;
    flex: none;
  }
  .cube {
    --e: calc(var(--s) * 0.56);
    position: relative;
    width: var(--e);
    height: var(--e);
    left: calc((var(--s) - var(--e)) / 2);
    top: calc(var(--s) * 0.24);
    transform-style: preserve-3d;
    transform: rotateX(-30deg) rotateY(45deg);
  }
  .spin .cube {
    animation: turn 9s linear infinite;
  }
  @keyframes turn {
    from {
      transform: rotateX(-30deg) rotateY(45deg);
    }
    to {
      transform: rotateX(-30deg) rotateY(405deg);
    }
  }
  .cube > div {
    position: absolute;
    inset: 0;
    background-color: var(--c);
    background-size: 100% 100%;
    image-rendering: pixelated;
    backface-visibility: hidden;
  }
  .top {
    transform: rotateX(90deg) translateZ(calc(var(--e) / 2));
  }
  .left {
    transform: translateZ(calc(var(--e) / 2));
    filter: brightness(0.8);
  }
  .right {
    transform: rotateY(90deg) translateZ(calc(var(--e) / 2));
    filter: brightness(0.62);
  }
</style>
