<script lang="ts" generics="T extends string">
  let {
    options,
    value,
    onchange,
    label,
    plain = false,
  }: { options: { value: T; label: string }[]; value: T; onchange: (v: T) => void; label: string; plain?: boolean } = $props()

  const index = $derived(Math.max(0, options.findIndex((o) => o.value === value)))

  function key(e: KeyboardEvent) {
    const ahead = document.documentElement.dir === 'rtl' ? 'ArrowLeft' : 'ArrowRight'
    const step = !['ArrowRight', 'ArrowLeft'].includes(e.key) ? 0 : e.key === ahead ? 1 : -1
    if (!step) return
    e.preventDefault()
    const next = (index + step + options.length) % options.length
    onchange(options[next].value)
    ;(e.currentTarget as HTMLElement).querySelectorAll('button')[next].focus()
  }
</script>

<div class={['seg', plain && 'plain']} role="radiogroup" tabindex="-1" aria-label={label} style:--n={options.length} style:--i={index} onkeydown={key}>
  <span class="thumb"></span>
  {#each options as o (o.value)}
    <button type="button" role="radio" aria-checked={o.value === value} tabindex={o.value === value ? 0 : -1} onclick={() => onchange(o.value)}>{o.label}</button>
  {/each}
</div>

<style>
  .seg {
    position: relative;
    display: grid;
    grid-template-columns: repeat(var(--n), 1fr);
    height: 32px;
    border: 1px solid var(--line-solid);
    background: color-mix(in srgb, var(--facet-1) 60%, var(--void));
  }
  /* the chosen one is lit from below */
  .thumb {
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
    width: calc(100% / var(--n));
    background: linear-gradient(0deg, color-mix(in srgb, var(--sig-0) 46%, transparent), color-mix(in srgb, var(--sig-0) 10%, transparent));
    transform: translateX(calc(var(--i) * 100% * var(--way)));
    transition: transform 0.34s var(--spring);
  }
  .thumb::after {
    content: '';
    position: absolute;
    inset: auto 0 -1px;
    height: 2px;
    background: var(--beam-hot);
    box-shadow: 0 0 12px var(--glow);
  }
  button {
    position: relative;
    min-width: 0;
    padding: 0 12px;
    overflow: hidden;
    font-weight: 450;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--mute);
    transition: color 0.2s;
  }
  button:hover,
  button[aria-checked='true'] {
    color: var(--ink);
  }
  @supports (corner-shape: bevel) {
    .seg {
      corner-shape: bevel;
      border-start-start-radius: 9px;
      border-end-end-radius: 9px;
      overflow: clip;
    }
  }
  /* in the title bar it stands without a frame, its light lies on the edge */
  .plain {
    display: inline-grid;
    grid-template-columns: repeat(var(--n), auto);
    height: 48px;
    border: 0;
    border-radius: 0;
    background: none;
    overflow: visible;
  }
  .plain .thumb {
    display: none;
  }
  .plain button {
    padding: 0 13px;
    overflow: visible;
  }
  .plain button::after {
    content: '';
    position: absolute;
    inset: auto 10px 9px;
    height: 2px;
    background: var(--beam-hot);
    box-shadow: 0 0 10px var(--glow);
    opacity: 0;
    transform: scaleX(0.3);
    transform-origin: var(--start) 50%;
    transition: opacity 0.2s, transform 0.3s var(--spring);
  }
  .plain button[aria-checked='true']::after {
    opacity: 1;
    transform: none;
  }
</style>
