<script lang="ts">
  import McButton from "./McButton.svelte";

  interface Props {
    label: string;
    value: boolean;
    w?: number;
    on?: string;
    off?: string;
    disabled?: boolean;
    tip?: string | null;
    onchange: (value: boolean) => void;
  }

  let { label, value, w = 150, on = "ON", off = "OFF", disabled = false, tip = null, onchange }: Props = $props();
</script>

<McButton label="{label}: {value ? on : off}" {w} {disabled} {tip} onclick={() => onchange(!value)} />
