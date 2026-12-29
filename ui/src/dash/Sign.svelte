<script lang="ts">
  import { signs } from './signs'

  let { name, size = 16 }: { name: keyof typeof signs; size?: number } = $props()
</script>

<span class={['sign', name]} style:width="{size}px" style:height="{size}px" aria-hidden="true">{@html signs[name]}</span>

<style>
  .sign {
    display: inline-block;
    flex: none;
  }
  .sign :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
  }
  .lines,
  .plane {
    transform: scaleX(var(--way));
  }
</style>
