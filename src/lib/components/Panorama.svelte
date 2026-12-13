<script lang="ts">
  import { textures } from "../textures.svelte";
  import { app } from "../app.svelte";

  const faces = $derived([0, 1, 2, 3, 4, 5].map((index) => textures.panoramaFace(index)));
  const hasPanorama = $derived(faces.every(Boolean));
  const theme = $derived(app.settings.theme);
  const tile = $derived(
    theme === "deepslate" ? textures.url("block/deepslate.png") : theme === "classic" ? textures.url("block/dirt.png") : null,
  );
</script>

<div class="backdrop" aria-hidden="true">
  {#if theme === "panorama" && hasPanorama}
    <div class="blur">
      <div class="scene">
        <div class="cube">
          <div class="face f0" style:background-image="url({faces[0]})"></div>
          <div class="face f1" style:background-image="url({faces[1]})"></div>
          <div class="face f2" style:background-image="url({faces[2]})"></div>
          <div class="face f3" style:background-image="url({faces[3]})"></div>
          <div class="face f4" style:background-image="url({faces[4]})"></div>
          <div class="face f5" style:background-image="url({faces[5]})"></div>
        </div>
      </div>
    </div>
    <div class="shade panorama-shade"></div>
  {:else if tile}
    <div class="tiles" class:classic={theme === "classic"} style:background-image="url({tile})"></div>
    <div class="shade tile-shade"></div>
  {:else}
    <div class="fallback"></div>
  {/if}
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 0;
    overflow: hidden;
    background: #0b0d10;
  }
  .blur {
    position: absolute;
    inset: -24px;
    filter: blur(5px) saturate(1.05);
  }
  .scene {
    position: absolute;
    inset: 0;
    perspective: 60vh;
    perspective-origin: 50% 50%;
  }
  .cube {
    position: absolute;
    left: 50%;
    top: 50%;
    width: 0;
    height: 0;
    transform-style: preserve-3d;
    transform: translateZ(60vh) rotateX(-6deg) rotateY(0deg);
    animation: spin 240s linear infinite;
  }
  :global(html.still) .cube {
    animation: none;
  }
  .face {
    position: absolute;
    width: 200vmax;
    height: 200vmax;
    left: -100vmax;
    top: -100vmax;
    background-size: 100% 100%;
    backface-visibility: hidden;
    outline: 2px solid transparent;
    scale: 1.004;
  }
  .f0 {
    transform: translateZ(-100vmax);
  }
  .f1 {
    transform: rotateY(-90deg) translateZ(-100vmax);
  }
  .f2 {
    transform: rotateY(180deg) translateZ(-100vmax);
  }
  .f3 {
    transform: rotateY(90deg) translateZ(-100vmax);
  }
  .f4 {
    transform: rotateX(-90deg) translateZ(-100vmax);
  }
  .f5 {
    transform: rotateX(90deg) translateZ(-100vmax);
  }
  @keyframes spin {
    from {
      transform: translateZ(60vh) rotateX(-6deg) rotateY(0deg);
    }
    to {
      transform: translateZ(60vh) rotateX(-6deg) rotateY(360deg);
    }
  }
  .shade {
    position: absolute;
    inset: 0;
  }
  .panorama-shade {
    background:
      radial-gradient(ellipse at 50% 40%, rgba(0, 0, 0, 0) 0%, rgba(0, 0, 0, 0.35) 70%, rgba(0, 0, 0, 0.6) 100%),
      linear-gradient(rgba(0, 0, 0, 0.18), rgba(0, 0, 0, 0.32));
  }
  .tiles {
    position: absolute;
    inset: 0;
    background-size: 64px 64px;
    image-rendering: pixelated;
  }
  .tiles.classic {
    filter: brightness(0.32);
  }
  .tile-shade {
    background: radial-gradient(ellipse at 50% 30%, rgba(0, 0, 0, 0.35), rgba(0, 0, 0, 0.75));
  }
  .fallback {
    position: absolute;
    inset: 0;
    background:
      repeating-linear-gradient(0deg, rgba(255, 255, 255, 0.025) 0 2px, transparent 2px 16px),
      repeating-linear-gradient(90deg, rgba(255, 255, 255, 0.025) 0 2px, transparent 2px 16px),
      radial-gradient(ellipse at 50% 0%, #2a3a2a 0%, #15181c 55%, #0b0c0e 100%);
  }
</style>
