<script lang="ts" module>
  export interface Entry {
    label?: string
    /** The keys that do the same. */
    keys?: string
    danger?: boolean
    checked?: boolean
    disabled?: boolean
    line?: boolean
    title?: boolean
    /** Wants to know where the menu was. */
    at?: boolean
    run?: (x: number, y: number) => void
  }

  /** No line at the ends, and no two in a row. */
  export function tidy(entries: Entry[]): Entry[] {
    return entries.filter((e, i) => !e.line || (i > 0 && i < entries.length - 1 && !entries[i + 1].line && entries.slice(0, i).some((x) => !x.line)))
  }
</script>

<script lang="ts">
  import { tick } from 'svelte'
  import { calm } from './motion'
  import Sign from './Sign.svelte'
  import { ltr } from './speech.svelte'

  let {
    entries,
    x,
    y,
    alignEnd = false,
    onclose,
  }: { entries: Entry[]; x: number; y: number; /** x is where it ends, not where it begins. */ alignEnd?: boolean; onclose: () => void } = $props()

  let menu: HTMLElement
  let place = $state({ left: 0, top: 0, ready: false })
  const opener = document.activeElement as HTMLElement | null
  const checks = $derived(entries.some((e) => e.checked !== undefined))

  $effect(() => {
    const w = menu.offsetWidth
    const h = menu.offsetHeight
    // it opens to where the text goes
    const back = alignEnd !== (document.documentElement.dir === 'rtl')
    place = {
      left: Math.max(6, Math.min(back ? x - w : x, innerWidth - w - 6)),
      top: Math.max(6, Math.min(y, innerHeight - h - 6)),
      ready: true,
    }
    // it can take the focus only once it is visible
    void tick().then(() => menu?.focus({ preventScroll: true }))
    return () => opener?.focus?.({ preventScroll: true })
  })

  function choose(e: Entry) {
    if (e.disabled) return
    onclose()
    e.run?.(place.left, place.top)
  }

  function key(e: KeyboardEvent) {
    e.stopPropagation()
    if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault()
      onclose()
      return
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
    e.preventDefault()
    const all = [...menu.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')]
    const i = all.indexOf(document.activeElement as HTMLButtonElement)
    const step = e.key === 'ArrowDown' ? 1 : -1
    all[i < 0 ? (step > 0 ? 0 : all.length - 1) : (i + step + all.length) % all.length]?.focus()
  }

  const pop = (_: Element, { duration = 130 } = {}) => ({
    duration: calm() ? 0 : duration,
    css: (k: number) => `opacity:${k}; transform: translateY(${(k - 1) * 6}px)`,
  })
</script>

<div class="catch" role="presentation" onpointerdown={onclose} oncontextmenu={(e) => { e.preventDefault(); onclose() }}></div>
<div
  class="menu plate"
  role="menu"
  tabindex="-1"
  bind:this={menu}
  style:left="{place.left}px"
  style:top="{place.top}px"
  style:visibility={place.ready ? 'visible' : 'hidden'}
  onkeydown={key}
  in:pop
  out:pop={{ duration: 90 }}
>
  {#each entries as e, i (i)}
    {#if e.line}
      <hr />
    {:else if e.title}
      <p>{e.label}</p>
    {:else}
      <button
        role={e.checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
        aria-checked={e.checked}
        class={[e.danger && 'danger']}
        disabled={e.disabled}
        onclick={() => choose(e)}
        onmouseenter={(ev) => ev.currentTarget.focus({ preventScroll: true })}
      >
        {#if checks}<span class="check">{#if e.checked}<Sign name="check" size={12} />{/if}</span>{/if}
        <span class="text">{e.label}</span>
        {#if e.keys}<span class="keys"><bdi>{ltr(e.keys)}</bdi></span>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .catch {
    position: fixed;
    inset: 0;
    z-index: 60;
  }
  .menu {
    position: fixed;
    z-index: 61;
    min-width: 200px;
    max-width: 380px;
    max-height: calc(100vh - 12px);
    padding: 8px 0;
    overflow-y: auto;
    outline: none;
  }
  .menu::-webkit-scrollbar {
    display: none;
  }
  @supports (corner-shape: bevel) {
    .menu {
      corner-shape: bevel;
      border-start-start-radius: 14px;
      border-end-end-radius: 14px;
    }
  }
  button {
    position: relative;
    display: flex;
    align-items: center;
    width: 100%;
    min-height: 31px;
    padding: 4px 17px;
    white-space: nowrap;
    text-align: start;
  }
  button:focus {
    outline: none;
    background: var(--lit);
  }
  button:focus::before {
    content: '';
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
    width: 2.5px;
    background: var(--sig-2);
  }
  button:disabled {
    color: var(--dim);
  }
  .danger {
    color: var(--danger);
  }
  .danger:focus {
    background: linear-gradient(var(--flow), rgb(255 85 72 / 0.3), rgb(255 85 72 / 0.05));
    color: #ffd9d4;
  }
  .danger:focus::before {
    background: var(--danger);
  }
  .check {
    display: grid;
    width: 25px;
    flex: none;
    color: var(--sig-2);
  }
  .text {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .keys {
    margin-inline-start: auto;
    padding-inline-start: 30px;
    font-size: 13px;
    color: var(--dim);
  }
  button:focus .keys {
    color: var(--mute);
  }
  hr {
    height: 1px;
    margin: 6px 16px;
    border: 0;
    background: var(--line-solid);
  }
  p {
    padding: 5px 17px 3px;
    font-size: 13px;
    color: var(--mute);
  }
</style>
