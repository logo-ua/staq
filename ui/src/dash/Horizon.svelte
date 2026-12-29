<script lang="ts">
  /** Lines that run away to the horizon: what an empty place looks like. */
  const lines = Array.from({ length: 16 }, (_, i) => {
    const side = i < 8 ? -1 : 1
    const n = i < 8 ? 7 - i : i - 8
    return { x1: 500 + side * (16 + n * 5), x2: 500 + side * (52 + n * 62) }
  })
</script>

<svg viewBox="0 0 1000 200" preserveAspectRatio="none" aria-hidden="true">
  {#each lines as l (l.x2)}<line x1={l.x1} y1="0" x2={l.x2} y2="200" />{/each}
</svg>

<style>
  svg {
    display: block;
    width: 100%;
    height: 100%;
    mask: linear-gradient(transparent, #000 85%);
  }
  line {
    stroke: var(--sig-0);
    stroke-width: 1;
    stroke-opacity: 0.75;
    vector-effect: non-scaling-stroke;
  }
</style>
