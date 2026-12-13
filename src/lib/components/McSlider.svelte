<script lang="ts">
  interface Props {
    value: number;
    min: number;
    max: number;
    step?: number;
    label: string;
    w?: number;
    format?: (value: number) => string;
    disabled?: boolean;
    onchange?: (value: number) => void;
  }

  let { value = $bindable(), min, max, step = 1, label, w, format = (v) => String(v), disabled = false, onchange }: Props = $props();
  const fraction = $derived(max > min ? Math.min(1, Math.max(0, (value - min) / (max - min))) : 0);
</script>

<label class="slider" class:disabled style="--f: {fraction}" style:width={w ? `calc(var(--u) * ${w})` : undefined}>
  <input type="range" {min} {max} {step} {disabled} bind:value onchange={() => onchange?.(value)} aria-label={label} />
  <span class="track" aria-hidden="true"></span>
  <span class="handle" aria-hidden="true"></span>
  <span class="caption mc">{label}: {format(value)}</span>
</label>

<style>
  .slider {
    position: relative;
    display: block;
    height: calc(var(--u) * 20);
    cursor: pointer;
    flex: none;
  }
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: pointer;
    z-index: 3;
  }
  .track {
    position: absolute;
    inset: 0;
    background: #000;
    border: var(--u) solid #a0a0a0;
  }
  .handle {
    position: absolute;
    top: 0;
    bottom: 0;
    width: calc(var(--u) * 8);
    left: calc((100% - var(--u) * 8) * var(--f));
    background: #8b8b8b;
    border: var(--u) solid #000;
    box-shadow: inset var(--u) var(--u) 0 #c6c6c6, inset calc(var(--u) * -1) calc(var(--u) * -1) 0 #555;
  }
  .caption {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
    z-index: 2;
    white-space: nowrap;
    color: #fff;
  }
  .slider:hover .track {
    border-color: #fff;
  }
  .disabled {
    cursor: default;
  }
  .disabled .caption {
    color: var(--c-gray);
  }
  input:focus-visible ~ .track {
    border-color: #fff;
  }
  :global(html.tex) .track {
    background: none;
    border: var(--u) solid transparent;
    border-image: var(--t-slider) 1 fill / var(--u) repeat;
    image-rendering: pixelated;
  }
  :global(html.tex) .slider:hover .track,
  :global(html.tex) input:focus-visible ~ .track {
    border-image-source: var(--t-slider-hover);
  }
  :global(html.tex) .handle {
    background: none;
    box-shadow: none;
    border: var(--u) solid transparent;
    border-image: var(--t-slider-handle) 1 fill / var(--u) repeat;
    image-rendering: pixelated;
  }
  :global(html.tex) .slider:hover .handle {
    border-image-source: var(--t-slider-handle-hover);
  }
</style>
