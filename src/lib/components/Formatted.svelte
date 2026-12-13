<script lang="ts">
  import { parseFormatted } from "../format";

  interface Props {
    text: string;
  }

  let { text }: Props = $props();
  const segments = $derived(parseFormatted(text));
</script>

{#each segments as segment, index (index)}<span
    style:color={segment.color}
    class:b={segment.bold}
    class:i={segment.italic}
    class:u={segment.underline}
    class:s={segment.strike}>{segment.text}</span
  >{/each}

<style>
  .b {
    font-weight: 700;
  }
  .i {
    font-style: italic;
  }
  .u {
    text-decoration: underline;
  }
  .s {
    text-decoration: line-through;
  }
  .u.s {
    text-decoration: underline line-through;
  }
</style>
