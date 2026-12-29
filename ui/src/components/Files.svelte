<script lang="ts">
  import { untrack } from 'svelte'
  import type { Entry } from '../dash/Menu.svelte'
  import { isRtl } from '../dash/speech.svelte'
  import { choose, chooseNone, dragOut, itemMenu, open, placeMenu, rename, sortBy, startRename } from '../lib/actions'
  import { bytes, fullDate } from '../lib/format'
  import { T } from '../lib/i18n.svelte'
  import { describe } from '../lib/kinds'
  import { base, BIN, split } from '../lib/path'
  import { dragPicture, warmUp } from '../lib/picture'
  import { app, crumbs, openTab, reveal, tab, title as title_, wanted, when, type Row } from '../lib/state.svelte'
  import type { Sort } from '../lib/types'
  import Empty from './Empty.svelte'
  import Face from './Face.svelte'
  import Icon from './Icon.svelte'

  let { onmenu }: { onmenu: (entries: Entry[], x: number, y: number) => void } = $props()

  const t = $derived(tab())
  // for what was found it matters where it lies, and only a list has room for that
  const grid = $derived(t.look.view === 'grid' && !t.found)
  const bin = $derived(t.path === BIN)
  const rows = $derived(t.rows)

  let box = $state<HTMLElement>()
  let top = $state(0)
  let width = $state(800)
  let height = $state(600)

  const PAD = 14
  const FOOT = 14
  const CELL = 132
  const line = $derived(grid ? 148 : 34)
  const columns = $derived(grid ? Math.max(1, Math.floor((width - PAD * 2) / CELL)) : 1)
  const cell = $derived((width - PAD * 2) / columns)
  const lines = $derived(Math.ceil(rows.length / columns))
  const first = $derived(Math.max(0, Math.floor(top / line) - 3))
  const last = $derived(Math.min(lines, Math.ceil((top + height) / line) + 3))
  const shown = $derived(rows.slice(first * columns, last * columns))

  // ---------------------------------------------------------------- scrolling

  $effect(() => {
    void t.jump
    void t.id
    if (!box) return
    const to = untrack(() => t.scroll)
    box.scrollTop = to
    top = box.scrollTop
  })

  $effect(() => {
    const row = wanted.row
    if (!row || !box || row.tab !== t.id) return
    const i = rows.findIndex((r) => r.key === row.key)
    untrack(() => {
      wanted.row = null
      if (i < 0 || !box) return
      const y = Math.floor(i / columns) * line
      if (y < box.scrollTop) box.scrollTop = Math.max(0, y - line)
      else if (y + line > box.scrollTop + height - FOOT) box.scrollTop = y + line - height + FOOT
    })
  })

  $effect(() => warmUp(shown))

  /** For the keys: how far a step up or down goes. */
  export function step(key: string): number {
    const page = Math.max(1, Math.floor((height - FOOT) / line)) * columns
    const way = isRtl() ? -1 : 1
    const steps: Record<string, number> = { ArrowUp: -columns, ArrowDown: columns, ArrowLeft: grid ? -way : 0, ArrowRight: grid ? way : 0, PageUp: -page, PageDown: page }
    return steps[key] ?? 0
  }

  // ---------------------------------------------------------------- the mouse

  const rowOf = (e: Event) => {
    const key = (e.target as HTMLElement).closest<HTMLElement>('[data-key]')?.dataset.key
    return key === undefined ? undefined : rows.find((r) => r.key === key)
  }

  let band = $state<{ x: number; y: number; w: number; h: number } | null>(null)
  let press: { x: number; y: number; row?: Row; grip: boolean; late: boolean; kept: ReadonlySet<string>; pointer: { x: number; y: number } } | null = null
  let sliding = 0

  function inside(e: PointerEvent) {
    const r = box!.getBoundingClientRect()
    // in Hebrew the scrollbar is on the other side
    return { x: e.clientX - r.left - box!.clientLeft, y: e.clientY - r.top + box!.scrollTop }
  }

  function down(e: PointerEvent) {
    if (!box || (e.target as HTMLElement).closest('input, button')) return
    // the scrollbar is not the list
    const { x } = inside(e)
    if (x < 0 || x > box.clientWidth) return
    const row = rowOf(e)
    if (app.renaming) (document.activeElement as HTMLElement)?.blur()
    box.focus({ preventScroll: true })
    if (e.button === 2) {
      if (row && !t.selected.has(row.key)) choose(row.key)
      if (!row) chooseNone()
      return
    }
    if (e.button !== 0) return
    const grip = !!row && (grid || t.selected.has(row.key) || !!(e.target as HTMLElement).closest('.grip'))
    const many = e.ctrlKey || e.shiftKey
    let late = false
    if (row && grip) {
      // one of several that are dragged together stays with them
      late = !many && t.selected.has(row.key)
      if (!late) choose(row.key, { toggle: e.ctrlKey, range: e.shiftKey })
    } else if (row && many) {
      choose(row.key, { toggle: e.ctrlKey, range: e.shiftKey })
    } else if (!many) {
      chooseNone()
      if (row) choose(row.key)
    }
    press = { ...inside(e), row, grip, late, kept: e.ctrlKey ? t.selected : new Set(), pointer: { x: e.clientX, y: e.clientY } }
  }

  function move(e: PointerEvent) {
    if (!press || !box || !(e.buttons & 1)) return
    if (!band && Math.hypot(e.clientX - press.pointer.x, e.clientY - press.pointer.y) < 5) return
    if (!band && press.row && press.grip) {
      const chosen = t.chosen
      press = null
      if (chosen.length && !bin) dragOut(chosen, dragPicture(chosen))
      return
    }
    if (!band) box.setPointerCapture(e.pointerId)
    press.pointer = { x: e.clientX, y: e.clientY }
    draw(e)
    // near the edge the list moves along
    const r = box.getBoundingClientRect()
    const pull = e.clientY < r.top + 24 ? e.clientY - r.top - 24 : e.clientY > r.bottom - 24 ? e.clientY - r.bottom + 24 : 0
    clearInterval(sliding)
    if (pull) {
      sliding = setInterval(() => {
        box!.scrollTop += pull / 2
        draw(e)
      }, 16) as unknown as number
    }
  }

  function draw(e: PointerEvent) {
    const now = inside(e)
    const x = Math.min(now.x, press!.x)
    const y = Math.max(0, Math.min(now.y, press!.y))
    band = { x, y, w: Math.abs(now.x - press!.x), h: Math.abs(now.y - press!.y) - Math.max(0, -Math.min(now.y, press!.y)) }
    const hit = new Set(press!.kept)
    const from = Math.floor(y / line)
    const to = Math.floor((y + band.h) / line)
    for (let l = from; l <= to && l < lines; l++) {
      for (let c = 0; c < columns; c++) {
        const left = PAD + (isRtl() ? columns - 1 - c : c) * cell
        if (grid && (left + cell - 10 < x || left + 10 > x + band.w)) continue
        const row = rows[l * columns + c]
        if (row) hit.add(row.key)
      }
    }
    t.selected = hit
  }

  function release() {
    clearInterval(sliding)
    if (press?.late && press.row && !band) choose(press.row.key)
    press = null
    band = null
  }

  function twice(e: MouseEvent) {
    if ((e.target as HTMLElement).closest('input')) return
    const row = rowOf(e)
    if (row) void open(row, { tab: e.ctrlKey })
  }

  function aside(e: MouseEvent) {
    const row = rowOf(e)
    if (e.button === 1 && row?.item.dir) openTab(row.path, false)
  }

  async function context(e: MouseEvent) {
    if ((e.target as HTMLElement).closest('input')) return
    e.preventDefault()
    let { clientX: x, clientY: y } = e
    const row = rowOf(e)
    if (row && !t.selected.has(row.key)) choose(row.key)
    // the key for menus means what is chosen, wherever the pointer is
    if (e.button !== 2 && t.chosen.length) {
      const r = box?.querySelector('.focus')?.getBoundingClientRect()
      if (r) [x, y] = [isRtl() ? r.right - 60 : r.left + 60, r.bottom]
      return onmenu(itemMenu(t.chosen), x, y)
    }
    onmenu(row ? itemMenu(t.chosen) : await placeMenu(), x, y)
  }

  // ---------------------------------------------------------------- a new name

  let name = $state('')
  function edit(input: HTMLInputElement, row: Row) {
    name = row.item.name
    input.value = name
    input.focus({ preventScroll: true })
    input.setSelectionRange(0, split(name, row.item.dir)[0].length)
  }
  function type(e: KeyboardEvent, row: Row) {
    e.stopPropagation()
    if (e.key === 'Escape') {
      app.renaming = null
      box?.focus({ preventScroll: true })
    } else if (e.key === 'Enter') {
      void rename(row, name)
      box?.focus({ preventScroll: true })
    } else if (e.key === 'Tab') {
      // on to the next one, for whole rows of new names
      e.preventDefault()
      const next = rows[rows.indexOf(row) + (e.shiftKey ? -1 : 1)]
      const key = next?.key
      void rename(row, name).then(() => {
        const r = key && t.rows.find((x) => x.key === key)
        if (r) {
          choose(r.key)
          startRename([r])
          reveal(t)
        }
      })
    }
  }

  // ---------------------------------------------------------------- the head

  const heads = $derived<[Sort, string][]>([
    ['name', T('col_name')],
    ['time', T(bin ? 'col_deleted' : 'col_changed')],
    ['size', T('col_size')],
  ])

  const where = (row: Row) => {
    const folder = row.item.folder
    if (!folder) return ''
    if (bin) return title_(folder)
    const way = crumbs(folder)
    return way.slice(-2).map((c) => c.name).join(isRtl() ? ' ‹ ' : ' › ')
  }
</script>

{#snippet title(row: Row)}
  {#if app.renaming === row.key}
    <input
      class="rename"
      dir="auto"
      aria-label={T('new_name')}
      spellcheck="false"
      use:edit={row}
      oninput={(e) => (name = e.currentTarget.value)}
      onkeydown={(e) => type(e, row)}
      onblur={() => app.renaming === row.key && void rename(row, name)}
    />
  {:else}
    <span class="grip name" dir="auto">{row.item.name}</span>
  {/if}
{/snippet}

{#if !grid}
  <div class={['head', bin && 'bin']}>
    {#each heads as [sort, text] (sort)}
      <button class={[sort, t.look.sort === sort && 'on']} onclick={() => sortBy(sort, t.look.sort === sort ? !t.look.descending : undefined)}>
        {text}{#if t.look.sort === sort}<Icon name={t.look.descending ? 'down' : 'up'} size={9} />{/if}
      </button>
    {/each}
  </div>
{/if}

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class={['files', 'scroll', grid ? 'grid' : 'list', app.drag?.target === t.path && 'target', t.waiting && 'waiting']}
  role="listbox"
  aria-multiselectable="true"
  aria-label={base(t.path)}
  tabindex="0"
  data-drop={t.path}
  bind:this={box}
  bind:clientWidth={width}
  bind:clientHeight={height}
  onscroll={() => {
    top = box!.scrollTop
    t.scroll = top
  }}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={release}
  onpointercancel={release}
  ondblclick={twice}
  onauxclick={aside}
  oncontextmenu={context}
>
  {#if rows.length}
    <div class="all" style:height="{lines * line + FOOT}px">
      <div class="some" style:transform="translateY({first * line}px)" style:--columns={columns}>
        {#each shown as row (row.key)}
          {@const chosen = t.selected.has(row.key)}
          {@const item = row.item}
          <div
            class={['row', chosen && 'chosen', t.focus === row.key && 'focus', app.cut.has(row.path) && 'cut', item.hidden && 'faded', item.dir && app.drag?.target === row.path && 'target']}
            role="option"
            aria-selected={chosen}
            tabindex="-1"
            data-key={row.key}
            data-drop={item.dir && !bin ? row.path : undefined}
          >
            {#if grid}
              <span class="grip big"><Face {item} path={row.path} size={84} /></span>
              {@render title(row)}
            {:else}
              <span class="main">
                <span class="grip"><Face {item} path={row.path} size={24} /></span>
                {@render title(row)}
                {#if item.link}<span class="mark"><Icon name="link" size={9} /></span>{/if}
                {#if where(row)}<span class="where" title={item.folder}><bdi>{where(row)}</bdi></span>{/if}
              </span>
              <span class="time num" title={item.time === null ? '' : fullDate(item.time)}>{when(item)}</span>
              <span class="size num" title={item.dir ? '' : describe(item)}>{item.size === null || (item.dir && !t.archive && !bin) ? '' : bytes(item.size)}</span>
            {/if}
          </div>
        {/each}
      </div>
      {#if band}
        <div class="band" style:left="{band.x}px" style:top="{band.y}px" style:width="{band.w}px" style:height="{band.h}px"></div>
      {/if}
    </div>
  {:else if !t.waiting}
    <Empty />
  {/if}
</div>

<style>
  .head {
    display: grid;
    flex: none;
    grid-template-columns: 1fr 172px 92px;
    height: 30px;
    margin-inline: 14px 24px;
    padding-inline: 48px 10px;
    background: linear-gradient(var(--flow), transparent, var(--line-solid) 8%, var(--line-solid) 70%, transparent) bottom / 100% 1px no-repeat;
    font-size: 13px;
    color: var(--mute);
  }
  .head button {
    display: flex;
    align-items: center;
    gap: 6px;
    text-align: start;
  }
  .head button:hover,
  .head .on {
    color: var(--ink);
  }
  .head .on :global(.icon) {
    color: var(--sig-2);
  }
  .head .size {
    justify-content: flex-end;
  }

  .files {
    position: relative;
    flex: 1;
    min-height: 0;
    outline: none;
  }
  .files.target {
    background: radial-gradient(90% 80% at 50% 100%, var(--wash), transparent);
    box-shadow: inset 0 0 0 1px var(--sig-1);
  }
  .waiting .all {
    opacity: 0.45;
    transition: opacity 0.2s;
  }
  .all {
    position: relative;
  }
  .some {
    padding: 0 14px;
  }

  .row {
    position: relative;
    outline: none;
  }
  .cut,
  .faded {
    opacity: 0.5;
  }

  .list .some {
    padding-top: 4px;
  }
  .list .row {
    display: grid;
    grid-template-columns: 1fr 172px 92px;
    align-items: center;
    height: 34px;
    padding-inline: 14px 10px;
  }
  .list .row:hover {
    background: linear-gradient(var(--flow), var(--hover), transparent 92%);
  }
  /* neighbours that are chosen together make one shape, with one bright edge */
  .list .chosen,
  .list .chosen:hover {
    background: var(--lit);
  }
  .list .chosen::before {
    content: '';
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
    width: 2.5px;
    background: var(--sig-2);
    box-shadow: 0 0 12px var(--glow);
  }
  .list .row.target {
    background: linear-gradient(var(--flow), color-mix(in srgb, var(--sig-1) 62%, transparent), var(--wash) 70%);
    box-shadow: inset 0 0 0 1px var(--sig-2);
  }
  .main {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
    padding-inline-end: 16px;
  }
  .list .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: pre;
  }
  .where {
    flex: 0 1 auto;
    overflow: hidden;
    font-size: 13px;
    color: var(--dim);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mark {
    display: grid;
    margin-inline-start: -4px;
    color: var(--dim);
  }
  .time,
  .size {
    font-size: 13px;
    color: var(--mute);
    white-space: nowrap;
  }
  .list .size {
    text-align: end;
  }

  .grid .some {
    display: grid;
    grid-template-columns: repeat(var(--columns), 1fr);
    padding-top: 4px;
  }
  .grid .row {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    height: 148px;
    padding: 8px 6px 0;
  }
  .big {
    position: relative;
    display: grid;
    width: 100px;
    height: 92px;
    flex: none;
    place-items: center;
  }
  .grid .row:hover .big {
    background: radial-gradient(closest-side, var(--fill), transparent);
  }
  .grid .chosen .big,
  .grid .row.target .big {
    background: linear-gradient(0deg, color-mix(in srgb, var(--sig-0) 44%, transparent), color-mix(in srgb, var(--sig-0) 8%, transparent));
  }
  .grid .chosen .big::after,
  .grid .row.target .big::after {
    content: '';
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    background: var(--beam-hot);
    box-shadow: 0 0 14px var(--glow);
  }
  @supports (corner-shape: bevel) {
    .big {
      corner-shape: bevel;
      border-start-start-radius: 12px;
    }
  }
  .grid .name {
    display: -webkit-box;
    max-width: 100%;
    overflow: hidden;
    padding: 1px 6px;
    font-size: 13px;
    line-height: 1.26;
    text-align: center !important;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .grid .chosen .name {
    color: var(--sig-3);
  }

  .rename {
    min-width: 0;
    border: 0;
    background: var(--facet-1);
    box-shadow: 0 0 0 1px var(--sig-2), 0 0 18px -4px var(--glow);
    outline: none !important;
    user-select: text;
  }
  .list .rename {
    flex: 1;
    max-width: 480px;
    height: 26px;
    margin-inline: -7px;
    padding: 0 7px;
  }
  .grid .rename {
    width: 100%;
    height: 24px;
    padding: 0 6px;
    font-size: 13px;
    text-align: center;
  }

  .band {
    position: absolute;
    border: 1px solid var(--sig-2);
    background: var(--wash);
    pointer-events: none;
  }

  /* the focus is seen only when it is moved with the keys */
  .files:focus-visible .focus:not(.chosen) {
    box-shadow: inset 0 0 0 1px var(--sig-2);
  }

  @media (max-width: 820px) {
    .head,
    .list .row {
      grid-template-columns: 1fr 0 84px;
    }
    .time,
    .head .time {
      overflow: hidden;
      visibility: hidden;
    }
  }
</style>
