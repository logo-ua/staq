import { settle } from '../dash/host'
import { ltr, speak, tag } from '../dash/speech.svelte'
import { bridge, Trouble } from './bridge'
import { date } from './format'
import { isKey, quote, T } from './i18n.svelte'
import type { IconName } from './icons'
import { describe, kindOf, setOpenable } from './kinds'
import { above, base, BIN, ext, isIn, join, parent, same } from './path'
import type { About, Boot, Drive, Item, Job, Known, Look, Old, Order, Question, Settings, Why } from './types'
import { grab } from './window'

/** Where one was, to come back to the same place. */
interface Spot {
  path: string
  focus: string | null
  scroll: number
}

export interface Row {
  key: string
  path: string
  item: Item
}

let requests = 0
let tabs = 0

export class Tab {
  readonly id = ++tabs
  path = $state('')
  items = $state.raw<Item[]>([])
  archive = $state.raw<About | null>(null)
  trouble = $state.raw<Why | null>(null)
  /** Shown only when it takes long. */
  waiting = $state.raw<{ done: number; total: number } | null>(null)
  query = $state('')
  found = $state.raw<Item[] | null>(null)
  seeking = $state(false)
  selected = $state.raw<ReadonlySet<string>>(new Set())
  focus = $state<string | null>(null)
  anchor: string | null = null
  scroll = 0
  /** Counts up whenever the list has to be put where `scroll` says. */
  jump = $state(0)
  back = $state.raw<Spot[]>([])
  ahead = $state.raw<Spot[]>([])
  request = 0
  search = 0
  /** Something changed while it was being read. */
  again = false

  look = $derived(lookOf(this.path))
  rows = $derived(arrange(this))
  chosen = $derived(this.rows.filter((r) => this.selected.has(r.key)))
}

export type Sheet =
  | { kind: 'settings' }
  | { kind: 'about' }
  | { kind: 'pack'; paths: string[]; names: string[] }
  | { kind: 'erase'; rows: Row[]; from: 'disk' | 'archive' | 'bin' }
  | { kind: 'empty' }
  | { kind: 'folder' }
  | { kind: 'closing' }
  | { kind: 'old'; list: Old[] }
  | { kind: 'details'; title: string; lines: { name: string; text: string }[] }

export interface Toast {
  id: number
  /** One that stays for long follows the language when that is changed. */
  text: string | (() => string)
  bad?: boolean
  action?: { label: string | (() => string); run: () => void }
}

class App {
  ready = $state(false)
  version = $state('')
  engine = $state(true)
  settings = $state<Settings>(null!)
  known = $state.raw<Known[]>([])
  drives = $state.raw<Drive[]>([])
  bin = $state.raw<[number, number]>([0, 0])
  tabs = $state<Tab[]>([])
  active = $state(0)
  jobs = $state.raw<Job[]>([])
  /** How many have ended. */
  ended = $state(0)
  questions = $state<Question[]>([])
  toast = $state<Toast | null>(null)
  edited = $state<{ file: string; path: string }[]>([])
  sheet = $state<Sheet | null>(null)
  /** Waits for a quiet moment to be asked about. */
  old = $state.raw<Old[] | null>(null)
  /** The key of the item whose name is being changed. */
  renaming = $state<string | null>(null)
  quick = $state(false)
  /** Paths that will go away when they are pasted. */
  cut = $state.raw<ReadonlySet<string>>(new Set())
  drag = $state<{ files: string[]; own: boolean; target: string | null; effect: string } | null>(null)
  searching = $state(false)
  typing = $state(false)
  maximized = $state(false)
  focused = $state(true)
}

export const app = new App()
export const tab = () => app.tabs[app.active]

// ------------------------------------------------------------------ order

const byName = $derived(new Intl.Collator(tag(), { numeric: true, sensitivity: 'base' }))

export function lookOf(path: string): Look {
  const own = app.settings.looks[path]
  if (own) return own
  const kind = app.known.find((k) => same(k.path, path))?.kind
  // the newest download is what one comes for
  if (kind === 'downloads') return { view: 'list', sort: 'time', descending: true }
  if (kind === 'pictures') return { view: 'grid', sort: 'time', descending: true }
  if (path === BIN) return { view: 'list', sort: 'time', descending: true }
  return app.settings.look
}

export function setLook(change: Partial<Look>) {
  const t = tab()
  const looks = { ...app.settings.looks, [t.path]: { ...t.look, ...change } }
  // nobody needs to remember a thousand folders
  const keys = Object.keys(looks)
  if (keys.length > 400) delete looks[keys[0]]
  save({ looks })
}

function arrange(t: Tab): Row[] {
  const from = t.found ?? t.items
  const { sort, descending } = t.look
  const hidden = app.settings.hidden || t.path === BIN
  const list = hidden ? [...from] : from.filter((i) => !i.hidden)
  const turn = descending ? -1 : 1
  const kinds = sort === 'kind' ? new Map(list.map((i) => [i, describe(i)])) : null
  list.sort((a, b) => {
    // what was deleted last comes first, whatever it is
    if (a.dir !== b.dir && t.path !== BIN) return a.dir ? -1 : 1
    let d = 0
    if (sort === 'time') d = (a.time ?? 0) - (b.time ?? 0)
    else if (sort === 'size') d = (a.size ?? 0) - (b.size ?? 0)
    else if (sort === 'kind') d = byName.compare(kinds!.get(a)!, kinds!.get(b)!) || byName.compare(ext(a.name), ext(b.name))
    return (d || byName.compare(a.name, b.name)) * (d || sort === 'name' ? turn : 1)
  })
  return list.map((item) => {
    const path = join(item.folder ?? t.path, item.name)
    return { item, path, key: item.id ?? (item.folder ? path : item.name) }
  })
}

// ------------------------------------------------------------------ going places

export function save(change: Partial<Settings>) {
  Object.assign(app.settings, change)
  if (change.language) speak(change.language)
  void bridge.saveSettings($state.snapshot(app.settings) as Settings).catch(() => {})
}

async function listBin(): Promise<Item[]> {
  return (await bridge.bin()).map((b) => ({ id: b.id, name: b.name, dir: b.dir, size: b.size, time: b.gone, folder: b.from }))
}

const known = (rows: Row[], wanted: Iterable<string>) => {
  const all = new Set(rows.map((r) => r.key))
  return new Set([...wanted].filter((k) => all.has(k)))
}

interface Going {
  tab?: Tab
  /** Names to select there. */
  select?: string[]
  spot?: Spot
  /** Whether it can be gone back from. */
  step?: 'new' | 'back' | 'ahead'
}

export async function go(path: string, how: Going = {}): Promise<boolean> {
  const t = how.tab ?? tab()
  const id = ++requests
  if (t.request) bridge.stop(t.request)
  t.request = id
  const slow = setTimeout(() => (t.waiting = { done: 0, total: 0 }), 300)
  try {
    const bin = path === BIN
    const listing = bin ? { path: BIN, items: await listBin(), archive: null } : await bridge.list(path, id)
    if (t.request !== id) return false
    stopSearch(t)
    const step = how.step ?? 'new'
    if (t.path && (t.path !== listing.path || step !== 'new')) {
      const here = { path: t.path, focus: t.focus, scroll: t.scroll }
      if (step === 'back') t.ahead = [here, ...t.ahead]
      else t.back = [...t.back, here].slice(-100)
      if (step === 'new') t.ahead = []
    }
    app.renaming = null
    t.trouble = null
    t.archive = listing.archive
    t.items = listing.items
    t.path = listing.path
    t.scroll = how.spot?.scroll ?? 0
    const wanted = how.select ?? (how.spot?.focus ? [how.spot.focus] : [])
    t.selected = how.select ? known(t.rows, wanted) : new Set()
    t.focus = known(t.rows, wanted).values().next().value ?? null
    t.anchor = t.focus
    if (how.select && t.focus) reveal(t)
    t.jump++
    if (!bin && !listing.archive && t === tab()) remember(listing.path)
    return true
  } catch (e) {
    if (t.request !== id) return false
    const why = e instanceof Trouble ? e.why : { kind: 'internal', text: String(e) }
    if (why.kind === 'cancelled') return false
    if (!t.path) {
      t.path = path
      t.trouble = why
    } else {
      say(because(why, base(path)), { bad: true })
    }
    return false
  } finally {
    clearTimeout(slow)
    if (t.request === id) {
      t.request = 0
      t.waiting = null
      if (t.again) {
        t.again = false
        void reload(t)
      }
    }
  }
}

let remembering = 0
function remember(folder: string) {
  clearTimeout(remembering)
  remembering = setTimeout(() => app.settings.folder !== folder && save({ folder }), 800) as unknown as number
}

/** The same place once more, without losing what is selected. */
export async function reload(t = tab(), select?: string[]) {
  if (t.request) t.again = true
  if (!t.path || t.request) return
  const { path } = t
  try {
    const listing = path === BIN ? { items: await listBin(), archive: null } : await bridge.list(path, ++requests)
    if (t.path !== path || t.request) return
    t.items = listing.items
    t.archive = listing.archive
    t.trouble = null
    if (select?.length) {
      t.selected = known(t.rows, select)
      t.focus = t.anchor = t.selected.values().next().value ?? null
      if (t.focus) reveal(t)
    } else {
      t.selected = known(t.rows, t.selected)
      if (t.focus && !t.rows.some((r) => r.key === t.focus)) t.focus = null
    }
  } catch (e) {
    if (t.path !== path) return
    // the folder is gone: the nearest one that is still there takes its place
    const up = parent(path)
    if (e instanceof Trouble && e.why.kind === 'missing' && up) {
      if (!(await go(up, { tab: t }))) t.trouble = e.why
    } else {
      t.trouble = e instanceof Trouble ? e.why : { kind: 'internal', text: String(e) }
    }
  }
}
/** The list shows the row with the focus when it is drawn next. */
export const wanted = $state({ row: null as { tab: number; key: string } | null })
export function reveal(t: Tab, key = t.focus) {
  if (key) wanted.row = { tab: t.id, key }
}

export function up() {
  const t = tab()
  const to = t.path && parent(t.path)
  if (to) void go(to, { select: [base(t.path)] })
}

export function back(t = tab()) {
  const spot = t.back.at(-1)
  if (!spot) return
  const rest = t.back.slice(0, -1)
  void go(spot.path, { tab: t, spot, step: 'back' }).then((ok) => ok && (t.back = rest))
}

export function ahead(t = tab()) {
  const spot = t.ahead[0]
  if (!spot) return
  const rest = t.ahead.slice(1)
  void go(spot.path, { tab: t, spot, step: 'ahead' }).then((ok) => ok && (t.ahead = rest))
}

export function openTab(path: string, show = true) {
  const t = new Tab()
  app.tabs.splice(app.active + 1, 0, t)
  // what was put in is a different object from what is kept
  const kept = app.tabs[app.active + 1]
  if (show) app.active++
  void go(path, { tab: kept })
}

export function closeTab(i: number) {
  // one is always open
  if (app.tabs.length < 2) return
  const [gone] = app.tabs.splice(i, 1)
  stopSearch(gone)
  if (app.active > i || app.active === app.tabs.length) app.active--
}

// ------------------------------------------------------------------ looking for something

let typed = 0
export function seek(text: string) {
  const t = tab()
  t.query = text
  clearTimeout(typed)
  if (!text.trim()) return stopSearch(t, false)
  typed = setTimeout(() => void look(t), 180) as unknown as number
}

async function look(t: Tab) {
  if (t.search) bridge.stop(t.search)
  const id = (t.search = ++requests)
  t.found = []
  t.selected = new Set()
  t.focus = null
  t.scroll = 0
  t.jump++
  t.seeking = true
  try {
    await bridge.search(t.path, t.query, app.settings.hidden, id)
  } catch (e) {
    if (t.search === id && e instanceof Trouble) say(because(e.why, base(t.path)), { bad: true })
  } finally {
    if (t.search === id) t.seeking = false
  }
}

export function stopSearch(t = tab(), all = true) {
  if (t.search) bridge.stop(t.search)
  t.search = 0
  t.seeking = false
  t.found = null
  if (all) {
    t.query = ''
    if (t === tab()) app.searching = false
  }
}

// ------------------------------------------------------------------ messages

let toasts = 0
let fading = 0
let stay = 0
/** The message waits to be seen. */
let held = false
export function say(text: Toast['text'], more: { bad?: boolean; action?: Toast['action']; stay?: number } = {}) {
  app.toast = { id: ++toasts, text, bad: more.bad, action: more.action }
  stay = more.stay ?? (more.action ? 7000 : 4500)
  fade()
}
/** A message goes away in a while, but not before the window has been looked at. */
export function fade(seen = app.focused || document.hasFocus()) {
  clearTimeout(fading)
  held = !!app.toast && !seen
  if (app.toast && seen) fading = setTimeout(() => (app.toast = null), stay) as unknown as number
}
/** Whoever moves the pointer here is looking. */
export const looked = () => held && fade(true)
export function hush() {
  clearTimeout(fading)
  app.toast = null
}

export function reason(why: Why): string {
  const key = `r_${why.kind}`
  if (isKey(key)) return T(key)
  // a number alone says little
  return why.text.startsWith('(') || !why.text ? `${T('r_other')} ${ltr(why.text)}`.trimEnd() : why.text
}
/** «Море.zip»: немає доступу */
export const because = (why: Why, name: string) => (name ? `${quote(name)}: ${reason(why)}` : reason(why)[0].toUpperCase() + reason(why).slice(1))

// ------------------------------------------------------------------ the sidebar

const usual = ['downloads', 'desktop', 'documents', 'pictures', 'videos', 'music', 'onedrive'] as const

/** What stands in the sidebar without having been pinned. */
export interface Place {
  /** What the settings call it. */
  key: string
  path: string
  icon: IconName
  drive?: Drive
}

/** Another stick under the same letter is another thing. */
const keyOf = (d: Drive) => (d.kind === 'removable' ? `stick:${d.path}${d.label}` : d.path)

export const places = (): Place[] => [
  ...usual.flatMap((kind) => app.known.filter((k) => k.kind === kind).map((k) => ({ key: kind, path: k.path, icon: kind }))),
  ...app.drives.map((drive) => ({ key: keyOf(drive), path: drive.path, icon: 'folder' as const, drive })),
  { key: 'bin', path: BIN, icon: 'bin' },
]
export const isListed = (p: Place) => !app.settings.unlisted.includes(p.key)

export function enlist(key: string, on: boolean) {
  const others = app.settings.unlisted.filter((k) => k !== key)
  save({ unlisted: on ? others : [...others, key] })
}

/** The sidebar as it is when nobody arranges it: folders, pinned ones, disks, the bin. */
function plain(): Place[] {
  const all = places()
  const folders = all.filter((p) => !p.drive && p.path !== BIN).length
  return all.toSpliced(folders, 0, ...app.settings.pinned.map((path) => ({ key: `pin:${path}`, path, icon: 'folder' as const })))
}

/** The names of all lines from top to bottom, with those that are away or hidden.
 *  What has no place yet gets it next to its usual neighbour. */
function lines(order: string[]): string[] {
  const all = [...new Set(order)]
  plain().forEach(({ key }, i, list) => {
    if (!all.includes(key)) all.splice(i ? all.indexOf(list[i - 1].key) + 1 : 0, 0, key)
  })
  return all
}

/** What is to be seen in the sidebar. */
export function side(order: string[] = app.settings.order): Place[] {
  const all = plain()
  return lines(order).flatMap((key) => all.find((p) => p.key === key && isListed(p)) ?? [])
}

/** The same order with one line moved to where it follows another, or to the top. */
export function moved(order: string[], key: string, after: string | null): string[] {
  const all = lines(order).filter((k) => k !== key)
  return all.toSpliced(after === null ? 0 : all.indexOf(after) + 1, 0, key)
}

export function arrangeSide(order: string[]) {
  // the usual order needs no remembering, and sticks that will never come back neither
  const usual = lines([])
  const here = lines(order).filter((k) => usual.includes(k))
  save({ order: here.join('\n') === usual.join('\n') ? [] : order.slice(-200) })
}

/** A stick that was taken away from there is meant to be seen when it is put in again. */
export function forgetSticks(present: Drive[]) {
  const there = new Set(present.map(keyOf))
  const unlisted = app.settings.unlisted.filter((k) => !k.startsWith('stick:') || there.has(k))
  if (unlisted.length < app.settings.unlisted.length) save({ unlisted })
}

// ------------------------------------------------------------------ names of places

export function driveName(d: Drive): string {
  const letter = d.path.replace(/[\\:]+$/, '')
  if (d.label) return letter.length === 1 ? `${d.label} (${letter})` : d.label
  const plain = T(`d_${d.kind}`)
  return letter ? `${plain} ${letter}` : plain
}

export function title(path: string): string {
  if (path === BIN) return T('bin')
  const own = app.known.find((k) => same(k.path, path))
  if (own) return own.kind === 'onedrive' ? 'OneDrive' : T(`p_${own.kind}`)
  const drive = app.drives.find((d) => same(d.path, path))
  return drive ? driveName(drive) : base(path)
}

/** The way here, beginning with the nearest place everybody knows. */
export function crumbs(path: string): { path: string; name: string }[] {
  if (path === BIN) return [{ path, name: title(path) }]
  const all = above(path)
  const start = all.findLastIndex((p) => app.known.some((k) => k.kind !== 'home' && same(k.path, p)) || app.settings.pinned.some((f) => same(f, p)))
  return all.slice(Math.max(0, start)).map((p) => ({ path: p, name: title(p) }))
}

export const freeSpace = (path: string) => app.drives.filter((d) => isIn(path, d.path)).sort((a, b) => b.path.length - a.path.length)[0] ?? null

export const when = (item: Item) => (item.time === null ? '' : date(item.time))

export const isArchive = (item: Item) => kindOf(item) === 'archive'

// ------------------------------------------------------------------ the beginning

settle({
  name: 'STAQ',
  t: T,
  grab,
  minimize: () => bridge.minimize(),
  toggleMaximize: () => bridge.toggleMaximize(),
  close: () => bridge.close(),
  visit: (what) => void bridge.visit(what).catch(() => {}),
  licenses: () => void bridge.licenses().catch(() => {}),
})

export async function begin(boot: Boot, orders: (all: Order[]) => void) {
  setOpenable(boot.archives)
  speak(boot.settings.language)
  Object.assign(app, { version: boot.version, settings: boot.settings, known: boot.known, drives: boot.drives, engine: boot.engine })
  app.tabs = [new Tab()]
  if (boot.drives.length) forgetSticks(boot.drives)
  const first = boot.known.find((k) => k.kind === 'downloads') ?? boot.known[0]
  const home = first?.path ?? boot.drives[0]?.path ?? ''
  const last = boot.settings.last ? boot.settings.folder : null
  const shown = boot.orders.some((o) => !o.unpack)
  // a folder on a computer that is off keeps everybody waiting for half a minute; the window does not wait with them
  const soon = (going: Promise<boolean>) => Promise.race([going, new Promise<false>((done) => setTimeout(() => done(false), 1500))])
  if (!shown && !(last && (await soon(go(last))))) await soon(go(home))
  app.ready = true
  if (boot.orders.length) orders(boot.orders)
  if (!boot.settings.greeted) {
    save({ greeted: true })
    // Windows lets nobody but the person change this
    setTimeout(() => say(() => T('greet'), { action: { label: () => T('choose_dots'), run: () => void bridge.defaultApps() }, stay: 20_000 }), 1500)
  }
}
