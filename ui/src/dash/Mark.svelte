<script lang="ts" module>
  /** Letters of one line, as if bent from wire. One of them is lit: the Q, which ends
      in light, and where there is none the first O. */
  const letters: Record<string, [string, number]> = {
    T: ['M0 1.200H15M7.500 1.200V20', 15],
    O: ['M4.900 1.200h6.200l3.700 3.700v10.200l-3.700 3.700H4.900l-3.700-3.700V4.900z', 16],
    R: ['M1.200 20V1.200h8.900l3.400 3.300v3.700l-3.400 3.300H1.200M8.300 11.500 13.800 20', 14.500],
    S: ['M13.400 1.200H4.500L1.200 4.500v2.200L4.500 10h5.700l3.300 3.300v2.200l-3.300 3.300H1', 14.700],
    A: ['M1.200 20V6.900l5.600-5.700h2.400l5.600 5.700V20M1.200 13.200h13.600', 16],
    F: ['M1.200 20V1.200H13M1.200 10.300h9.900', 13],
    L: ['M1.200 0v18.800H13', 13],
    I: ['M1.200 0v20', 2.400],
    Y: ['M1 0v5.200L5.200 10h4.600L14 5.200V0M7.500 10v10', 15],
    N: ['M1.200 20V1.200h1.500l9.600 17.600h1.500V0', 15],
    P: ['M1.200 20V1.200h8.900l3.400 3.300v3.900l-3.400 3.300H1.200', 14.700],
    E: ['M13.200 1.200H1.200v17.600h12M1.200 10h9.900', 13.200],
    C: ['M14 1.200H4.900L1.200 4.900v10.200l3.700 3.700H14', 14],
    D: ['M1.200 1.200h8.400l5.200 5.200v7.200l-5.200 5.200H1.200z', 16],
    K: ['M1.200 0v20M13.200 0 1.200 12.700M5.600 8.050 13.340 20', 14.2],
    M: ['M1.200 20V1.200h1.700l6.600 10.300 6.600-10.300h1.700V20', 19],
  }
  const Q = { ring: 'M10.800 18.800H5.600L1.200 15.200V6l3.700-4.800h7.500l3.600 3.700v7.600', tail: 'M10.300 12.300 17.400 20' }

  export function drawn(word: string, gap = 4.6) {
    let x = 0
    const lit = word.includes('Q') ? word.indexOf('Q') : word.indexOf('O')
    const parts = [...word].map((l, i) => {
      const at = x
      x += (l === 'Q' ? 17.4 : letters[l][1]) + gap
      return { l, x: at, d: l === 'Q' ? '' : letters[l][0], lit: i === lit }
    })
    return { parts, width: x - gap }
  }
</script>

<script lang="ts">
  let { word, height = 14 }: { word: string; height?: number } = $props()
  const w = $derived(drawn(word))
  const scale = $derived(height / 20)
</script>

<svg class="mark" viewBox="-0.500 0 {w.width + 1.5} 20.600" width={(w.width + 1.5) * scale} height={20.6 * scale} role="img" aria-label={word}>
  {#each w.parts as p, i (i)}
    <g transform="translate({p.x} 0)">
      {#if p.l === 'Q'}
        <path class="lit" d={Q.ring} />
        <path class="tail" d={Q.tail} />
      {:else}
        <path class={[p.lit && 'lit']} d={p.d} />
      {/if}
    </g>
  {/each}
</svg>

<style>
  .mark {
    display: block;
    flex: none;
    overflow: visible;
  }
  path {
    fill: none;
    stroke: var(--ink);
    stroke-width: 2.4;
    stroke-linejoin: miter;
  }
  .lit {
    stroke: var(--sig-2);
  }
  .tail {
    stroke: #fff;
  }
</style>
