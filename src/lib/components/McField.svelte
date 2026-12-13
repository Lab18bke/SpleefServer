<script lang="ts">
  interface Props {
    value: string;
    label?: string;
    placeholder?: string;
    mono?: boolean;
    disabled?: boolean;
    maxlength?: number;
    autofocus?: boolean;
    error?: string | null;
    onenter?: () => void;
    oninput?: (value: string) => void;
  }

  let { value = $bindable(), label, placeholder = "", mono = false, disabled = false, maxlength, autofocus = false, error = null, onenter, oninput }: Props = $props();
  let element: HTMLInputElement | undefined = $state();

  $effect(() => {
    if (autofocus && element) element.focus();
  });
</script>

<label class="field">
  {#if label}<span class="mc label">{label}</span>{/if}
  <span class="box">
    <input
      bind:this={element}
      bind:value
      class:mono
      {placeholder}
      {disabled}
      {maxlength}
      spellcheck="false"
      autocomplete="off"
      oninput={() => oninput?.(value)}
      onkeydown={(event) => {
        if (event.key === "Enter") onenter?.();
      }}
    />
  </span>
  {#if error}<span class="mc err">{error}</span>{/if}
</label>

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: calc(var(--u) * 2);
    min-width: 0;
  }
  .label {
    color: var(--c-gray);
  }
  .box {
    display: flex;
    height: calc(var(--u) * 20);
    background: #000;
    border: var(--u) solid #a0a0a0;
  }
  .box:focus-within {
    border-color: #fff;
  }
  input {
    width: 100%;
    height: 100%;
    background: transparent;
    border: 0;
    outline: none;
    padding: 0 calc(var(--u) * 3);
    color: #e0e0e0;
    font-family: var(--font-mc);
    font-size: calc(var(--u) * 8);
    caret-color: #e0e0e0;
    user-select: text;
  }
  input.mono {
    font-family: var(--font-mono);
    font-size: 12px;
  }
  input::placeholder {
    color: #707070;
  }
  input:disabled {
    color: #707070;
  }
  .err {
    color: var(--c-red);
  }
  :global(html.tex) .box {
    background: none;
    border: var(--u) solid transparent;
    border-image: var(--t-text-field) 1 fill / var(--u) repeat;
    image-rendering: pixelated;
  }
  :global(html.tex) .box:focus-within {
    border-image-source: var(--t-text-field-focus);
  }
</style>
