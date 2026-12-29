<script lang="ts">
  import { flushSync, tick } from 'svelte'
  import { flip } from 'svelte/animate'
  import { eject, takeFromSide } from '../lib/actions'
  import { bytes } from '../lib/format'
  import { T } from '../lib/i18n.svelte'
  import { BIN, isIn, same } from '../lib/path'
  import { app, arrangeSide, driveName, go, moved, openTab, side, tab, title, type Place } from '../lib/state.svelte'
  import type { Drive } from '../lib/types'
  import { grab } from '../lib/window'
  import Bar from '../dash/Bar.svelte'
  import Mark from '../dash/Mark.svelte'
  import type { Entry } from '../dash/Menu.svelte'
  import MenuButton from '../dash/MenuButton.svelte'
  import { calm } from '../dash/motion'
  import Icon from './Icon.svelte'

  let { onmenu, onmain }: { onmenu: (entries: Entry[], x: number, y: number) => void; onmain: (x: number, y: number) => void } = $props()

  /** The order while a line is on its way to another place. */
  let draft = $state.raw<string[] | null>(null)
  /** That line, and where its top is. */
  let held = $state<{ key: string; top: number } | null>(null)
  /** Let go of, and still on its way home. */
  let landing = $state<string | null>(null)
  let nav: HTMLElement

  const list = $derived(side(draft ?? app.settings.order))
  /** The disks have a title as long as they stand together after everything else. */
  const disks = $derived.by(() => {
    const first = list.findIndex((p) => p.drive)
    const rest = first < 0 ? [] : list.slice(first)
    return rest.every((p, i) => p.drive || (p.path === BIN && i === rest.length - 1)) ? first : -1
  })

  /** The deepest of the places here that leads to where we are. */
  const here = $derived.by(() => {
    const path = tab().path
    if (path === BIN) return BIN
    const all = list.map((p) => p.path).filter((p) => p !== BIN && path && isIn(path, p))
    return all.sort((a, b) => b.length - a.length)[0] ?? ''
  })

  /** Can be taken out. */
  const goes = (d: Drive) => d.kind === 'removable' || (d.kind === 'optical' && !!d.total)

  function press(e: MouseEvent, path: string) {
    if (carried) return
    if (e.button === 1 || e.ctrlKey) openTab(path)
    else void go(path)
  }

  // -------------------------------------------------------------- moving lines

  /** The last press has moved something, so it was not a click. */
  let carried = false

  const slot = (key: string) => nav.children[list.findIndex((p) => p.key === key)] as HTMLElement
  /** Where a line is, whatever moves there at the moment. */
  function place(key: string): { top: number; height: number } {
    const all = slot(key)
    const { offsetHeight: height } = all.lastElementChild as HTMLElement
    return { top: all.offsetTop + all.offsetHeight - height, height }
  }
  const middle = (key: string) => place(key).top + place(key).height / 2

  function hold(e: PointerEvent, key: string) {
    carried = false
    if (e.button !== 0 || e.pointerType === 'touch' || e.ctrlKey) return
    const { clientX, clientY, pointerId } = e
    const inside = clientY - (e.currentTarget as HTMLElement).getBoundingClientRect().top
    let y = clientY
    let frame = 0

    function follow() {
      const box = nav.getBoundingClientRect()
      const { height } = place(key)
      const top = Math.max(0, Math.min(y - box.top + nav.scrollTop - inside, nav.scrollHeight - height))
      held = { key, top }
      // it changes places with every neighbour whose middle it has passed
      for (let n = list.length; n > 0; n--) {
        const i = list.findIndex((p) => p.key === key)
        const [before, after] = [list[i - 1], list[i + 1]]
        let to: string | null
        if (before && top + height / 2 < middle(before.key)) to = list[i - 2]?.key ?? null
        else if (after && top + height / 2 > middle(after.key)) to = after.key
        else break
        flushSync(() => (draft = moved(draft ?? app.settings.order, key, to)))
      }
    }
    // near the ends the list goes on by itself
    function roll() {
      const box = nav.getBoundingClientRect()
      const step = y < box.top + 24 ? -6 : y > box.bottom - 24 ? 6 : 0
      const before = nav.scrollTop
      nav.scrollTop += step
      if (nav.scrollTop !== before) follow()
      frame = requestAnimationFrame(roll)
    }
    function move(e: PointerEvent) {
      y = e.clientY
      if (!held) {
        if (Math.hypot(e.clientX - clientX, y - clientY) < 5) return
        carried = true
        nav.setPointerCapture(pointerId)
        frame = requestAnimationFrame(roll)
      }
      follow()
    }
    function end(keep: boolean) {
      cancelAnimationFrame(frame)
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', up)
      window.removeEventListener('pointercancel', stop)
      window.removeEventListener('blur', stop)
      window.removeEventListener('keydown', escape, true)
      if (!held) return
      if (nav.hasPointerCapture(pointerId)) nav.releasePointerCapture(pointerId)
      if (keep && draft) arrangeSide(draft)
      landing = key
      setTimeout(() => landing === key && (landing = null), 260)
      held = draft = null
    }
    const up = () => end(true)
    const stop = () => end(false)
    const escape = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || !held) return
      e.preventDefault()
      e.stopPropagation()
      end(false)
    }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', up)
    window.addEventListener('pointercancel', stop)
    window.addEventListener('blur', stop)
    window.addEventListener('keydown', escape, true)
  }

  /** The same without a mouse. */
  async function step(e: KeyboardEvent, key: string) {
    const by = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0
    if (!by || !e.altKey) return
    e.preventDefault()
    e.stopPropagation()
    const i = list.findIndex((p) => p.key === key)
    const to = by < 0 ? list[i - 2] : list[i + 1]
    if (!list[i + by]) return
    arrangeSide(moved(app.settings.order, key, to?.key ?? null))
    await tick()
    slot(key).querySelector<HTMLElement>('.row')?.focus()
  }

  function menu(e: MouseEvent, path: string, more: Entry[] = []) {
    e.preventDefault()
    e.stopPropagation()
    onmenu(
      [
        { label: T('open'), run: () => void go(path) },
        { label: T('open_tab'), run: () => openTab(path) },
        { line: true },
        ...more,
        { label: T('side_off'), run: () => takeFromSide(path) },
      ],
      e.clientX,
      e.clientY,
    )
  }

  function extra({ path, drive }: Place): Entry[] {
    if (path === BIN) return [{ label: T('empty_bin_dots'), danger: true, disabled: !app.bin[0], run: () => (app.sheet = { kind: 'empty' }) }, { line: true }]
    if (drive?.kind === 'removable' || drive?.kind === 'optical') return [{ label: T('eject'), run: () => void eject(path) }, { line: true }]
    return []
  }

  function outside(e: MouseEvent) {
    e.preventDefault()
    onmenu(
      [
        { label: T('side_setup'), run: () => (app.sheet = { kind: 'settings' }) },
        { label: T('s_usual'), disabled: !app.settings.order.length, run: () => arrangeSide([]) },
      ],
      e.clientX,
      e.clientY,
    )
  }
</script>

{#snippet row(p: Place)}
  {@const d = p.drive}
  <button
    class={['row', d && 'tall', d && goes(d) && 'goes', same(here, p.path) && 'here', app.drag?.target === p.path && 'target']}
    data-drop={p.path}
    title={held || p.path === BIN ? undefined : d ? (d.total ? T('free_of', { free: bytes(d.free), total: bytes(d.total) }) : undefined) : p.path}
    onpointerdown={(e) => hold(e, p.key)}
    onclick={(e) => press(e, p.path)}
    onauxclick={(e) => e.button === 1 && press(e, p.path)}
    onkeydown={(e) => step(e, p.key)}
    oncontextmenu={(e) => menu(e, p.path, extra(p))}
  >
    {#if d}
      {@const used = d.total ? 1 - d.free / d.total : 0}
      <span class="two">
        <span class="name" dir="auto">{driveName(d)}</span>
        <span class="sub num">{d.total ? bytes(d.free) : T('empty_word')}</span>
        <span class="much"><Bar thin part={used} tone={used > 0.93 ? 'full' : undefined} /></span>
      </span>
    {:else}
      <Icon name={p.icon} size={17} /><span class="name" dir="auto">{title(p.path)}</span>
    {/if}
  </button>
  {#if d && goes(d)}
    <button class="eject" aria-label={T('eject_it', { name: driveName(d) })} title={T('eject')} onclick={() => void eject(d.path)}><Icon name="eject" size={13} /></button>
  {/if}
{/snippet}

<aside>
<div class="brand" role="presentation" onmousedown={grab}><MenuButton onopen={onmain} /><Mark word="STAQ" height={14} /></div>
<nav bind:this={nav} class={['scroll', held && 'moving']} aria-label={T('places')} onmousedown={grab} oncontextmenu={outside}>
  {#each list as p, i (p.key)}
    <div class={{ last: p.path === BIN && i === list.length - 1 }} animate:flip={{ duration: held?.key === p.key || calm() ? 0 : 220 }}>
      {#if i === disks}<h2><span>{T('disks')}</span><span>{T('free_word')}</span></h2>{/if}
      <div
        class={['line', held?.key === p.key && 'held', landing === p.key && 'landing']}
        style:transform={held?.key === p.key && list ? `translateY(${held.top - place(p.key).top}px)` : null}
      >
        {@render row(p)}
      </div>
    </div>
  {/each}
</nav>
</aside>

<style>
  aside {
    position: relative;
    display: flex;
    flex-direction: column;
    width: 222px;
    min-height: 0;
    background:
      linear-gradient(180deg, transparent, color-mix(in srgb, var(--void) 55%, transparent) 86%),
      linear-gradient(var(--flow), transparent 58%, color-mix(in srgb, var(--void) 82%, transparent)),
      var(--facets);
  }
  aside::after {
    content: '';
    position: absolute;
    inset-block: 0;
    inset-inline-end: 0;
    width: 1px;
    background: linear-gradient(transparent, var(--line-solid) 9%, var(--line-solid) 70%, color-mix(in srgb, var(--horizon) 60%, var(--line-solid)));
  }
  .brand {
    display: flex;
    flex: none;
    align-items: center;
    gap: 9px;
    height: 48px;
    padding-inline-start: 8px;
  }
  nav {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 1px;
    min-height: 0;
    /* a disk, the tallest line, has to fit above the first one while it is moved */
    padding: 12px 0 10px;
    scrollbar-gutter: auto;
  }
  nav::-webkit-scrollbar {
    display: none;
  }
  div:first-child > h2 {
    margin-top: 4px;
  }
  h2 {
    display: flex;
    justify-content: space-between;
    margin: 18px 0 3px;
    padding-block: 0;
    padding-inline: 20px 16px;
    font-size: 13px;
    font-weight: 400;
    color: var(--dim);
  }
  .row {
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    gap: 12px;
    width: 100%;
    height: 34px;
    padding-block: 0;
    padding-inline: 20px 16px;
    text-align: start;
    color: var(--dim);
  }
  .row:hover {
    background: linear-gradient(var(--flow), var(--fill), transparent);
    color: var(--mute);
  }
  .row.here {
    background: var(--lit);
    color: var(--sig-3);
  }
  .row.here::before {
    content: '';
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
    width: 2.5px;
    background: linear-gradient(var(--sig-3), var(--sig-1));
    box-shadow: 0 0 12px 1px var(--glow);
  }
  .row.target {
    background: linear-gradient(var(--flow), color-mix(in srgb, var(--sig-1) 62%, transparent), var(--wash));
    color: #fff;
  }
  .name {
    overflow: hidden;
    color: var(--ink);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .line {
    position: relative;
    transition: transform 0.24s var(--spring), background 0.24s, box-shadow 0.24s;
  }
  .landing,
  .held {
    z-index: 1;
  }
  .held {
    background: var(--facet-4);
    box-shadow: inset 0 0 0 1px var(--sig-0), var(--shade);
    transition: background 0.12s, box-shadow 0.12s;
  }
  .moving,
  .moving .row {
    cursor: grabbing;
  }
  .tall {
    height: 46px;
  }
  .two {
    display: grid;
    flex: 1;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: baseline;
    gap: 6px 10px;
    min-width: 0;
    line-height: 1.25;
  }
  .sub {
    font-size: 13px;
    white-space: nowrap;
    color: var(--mute);
  }
  .much {
    grid-column: 1 / -1;
  }
  .goes .sub {
    margin-inline-end: 22px;
  }
  .eject {
    position: absolute;
    top: 9px;
    inset-inline-end: 11px;
    display: grid;
    width: 24px;
    height: 24px;
    place-items: center;
    color: var(--mute);
  }
  .eject:hover {
    color: var(--ink);
  }
  .last {
    margin-top: auto;
    padding-top: 12px;
  }
</style>
