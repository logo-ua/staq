<script lang="ts">
  import type { Snippet } from 'svelte'
  import { cubicOut } from 'svelte/easing'
  import { host } from './host'
  import { calm } from './motion'

  let {
    label,
    width = 460,
    step = 0,
    onclose,
    children,
  }: {
    label: string
    width?: number
    /** Changes when the contents do, so the keyboard focus moves along. */
    step?: number
    onclose: () => void
    children: Snippet
  } = $props()

  let dialog: HTMLElement
  const opener = document.activeElement as HTMLElement | null

  $effect(() => {
    void step
    const first = dialog.querySelector<HTMLElement>('[data-autofocus]') ?? dialog
    first.focus({ preventScroll: true })
  })
  $effect(() => () => opener?.focus?.({ preventScroll: true }))

  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation()
      onclose()
      return
    }
    if (e.key !== 'Tab') return
    const all = [...dialog.querySelectorAll<HTMLElement>('button, input, select, [tabindex="0"]')].filter(
      (n) => !n.hasAttribute('disabled') && n.tabIndex >= 0 && n.offsetParent,
    )
    if (!all.length) return
    const i = all.indexOf(document.activeElement as HTMLElement)
    if (e.shiftKey && i <= 0) {
      e.preventDefault()
      all[all.length - 1].focus()
    } else if (!e.shiftKey && i === all.length - 1) {
      e.preventDefault()
      all[0].focus()
    }
  }

  // the strip where the title bar is still moves the window
  function outside(e: MouseEvent) {
    if (e.clientY < 48) host.grab(e)
    else onclose()
  }

  const rise = (_: Element, { duration = 280 } = {}) => ({
    duration: calm() ? 0 : duration,
    easing: cubicOut,
    css: (k: number) => `opacity:${k}; transform: translateY(${(1 - k) * 16}px)`,
  })
  const veil = (_: Element, { duration = 200 } = {}) => ({
    duration: calm() ? 0 : duration,
    css: (k: number) => `opacity:${k}`,
  })
</script>

<div class="layer" role="presentation" onkeydown={key}>
  <div class="scrim" role="presentation" transition:veil onmousedown={outside}></div>
  <div class="sheet plate" role="dialog" aria-modal="true" aria-label={label} tabindex="-1" style:width="{width}px" bind:this={dialog} in:rise out:rise={{ duration: 150 }}>
    {@render children()}
  </div>
</div>

<style>
  .layer {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    place-items: center;
    padding: 20px;
  }
  /* in a narrow window the sheet would run under the window buttons */
  @media (max-width: 840px) {
    .layer {
      padding: 52px 20px 20px;
    }
  }
  @media (max-width: 480px) {
    .layer {
      padding: 50px 10px 10px;
    }
  }
  .scrim {
    position: absolute;
    inset: 0;
    background: var(--scrim);
  }
  .sheet:focus-visible {
    outline: none;
  }
  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    max-width: 100%;
    max-height: 100%;
    overflow: hidden;
    background:
      linear-gradient(180deg, color-mix(in srgb, var(--panel) 20%, transparent), var(--panel) 62%),
      var(--facets);
  }
  @supports (corner-shape: bevel) {
    .sheet {
      corner-shape: bevel;
      border-start-start-radius: 24px;
      border-end-end-radius: 24px;
    }
  }
</style>
