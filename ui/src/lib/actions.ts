import type { Entry } from '../dash/Menu.svelte'
import { bridge, Trouble } from './bridge'
import { archives, bytes, files, objects } from './format'
import { quote, T, type Key } from './i18n.svelte'
import { hasInside, isWebImage, kindOf } from './kinds'
import { base, BIN, ext, isIn, join, parent, same, split } from './path'
import {
  app, because, crumbs, driveName, enlist, forgetSticks, go, hush, isListed, openTab, places, reload, reveal, save, say, setLook, tab, title, type Row,
} from './state.svelte'
import type { DragNews, End, Job, Order, PackOptions, Question, Sort } from './types'

// ------------------------------------------------------------------ long work

const waiting = new Map<number, (end: End) => void>()
const early = new Map<number, End>()
/** News of a job may come late, after the news of its end. */
const over = new Set<number>()

function finished(end: End) {
  over.add(end.id)
  app.ended++
  app.jobs = app.jobs.filter((j) => j.id !== end.id)
  app.questions = app.questions.filter((q) => q.job !== end.id)
  const then = waiting.get(end.id)
  if (then) {
    waiting.delete(end.id)
    then(end)
  } else if (end.kind === 'sweep') {
    // nobody has started this one here
    tell(end, {})
    void reload()
  } else {
    early.set(end.id, end)
  }
}

/** Waits until a job is over, tells how it went and shows what it made. */
async function run(start: Promise<number>, how: { quiet?: boolean; look?: string } = {}): Promise<End | null> {
  let id: number
  try {
    id = await start
  } catch (e) {
    if (e instanceof Trouble) say(because(e.why, ''), { bad: true })
    return null
  }
  if (!id) return null
  const there = early.get(id)
  early.delete(id)
  const end = there ?? (await new Promise<End>((then) => waiting.set(id, then)))
  tell(end, how)
  const t = tab()
  const here = end.report.made.filter((p) => parent(p) !== null && same(parent(p)!, t.path)).map(base)
  await reload(t, here)
  return end
}

const names = (paths: string[]) => (paths.length === 1 ? quote(base(paths[0])) : objects(paths.length))

/** What has been in Downloads for a month went to the bin by itself. */
function swept({ report }: End) {
  const folder = app.known.find((k) => k.kind === 'downloads')?.path ?? ''
  const went = report.files ? T('went', { n: objects(report.files) }) : ''
  if (!report.failed.length) return went ? say(went, { action: { label: T('bring_back'), run: () => void run(bridge.sweepBack()) }, stay: 15_000 }) : undefined
  // these are never deleted for good without being asked about
  const big = report.failed.map((f) => join(folder, f.name))
  const rows = big.map((path) => ({ key: path, path, item: { name: base(path), dir: false, size: null, time: null } }))
  say(went ? T('went_big', { went, what: names(big) }) : T('only_big', { what: names(big) }), { action: { label: T('erase_dots'), run: () => askErase(rows, 'disk') }, stay: 30_000 })
}
export function sweepAgree(now: boolean) {
  app.old = null
  bridge.sweepAgree(now)
  if (!now) say(T('another_month'))
}

function tell(end: End, { quiet = false, look = '' }) {
  if (end.kind === 'sweep') return swept(end)
  const { made, failed, hurt } = end.report
  const undo = end.undo ? { label: T('undo'), run: takeBack } : undefined
  const show = look && made.length ? { label: T('show'), run: () => void go(look, { select: made.map(base) }) } : undefined
  if (end.error) {
    if (end.error.kind === 'cancelled') return undo ? say(T('stopped'), { action: { label: T('undo_done'), run: takeBack } }) : undefined
    return say(because(end.error, ''), { bad: true })
  }
  const lines = [
    ...failed.map((f) => ({ name: f.name, text: because(f.why, '') })),
    ...hurt.map((name) => ({ name, text: T(end.kind === 'test' ? 'damaged' : 'damaged_in') })),
  ]
  if (lines.length) {
    // whoever asked for it asks what to do with those
    if (end.kind === 'recycle' && failed.every((f) => f.why.kind === 'nobin')) return
    if (lines.length === 1 && !made.length && failed.length) return say(because(failed[0].why, failed[0].name), { bad: true })
    const what = end.kind === 'test' ? T('damaged_n', { n: files(hurt.length) }) : T('partly', { n: files(lines.length) })
    const details = { label: T('details'), run: () => (app.sheet = { kind: 'details', title: what, lines }) } as const
    return say(what, { bad: true, action: details, stay: 12_000 })
  }
  if (quiet) return
  switch (end.kind) {
    case 'copy':
      return made.length ? say(T(show ? 'taken' : 'copied', { what: names(made) }), { action: show ?? undo }) : undefined
    case 'move':
      return made.length ? say(T('moved', { what: names(made) }), { action: undo }) : undefined
    case 'unpack':
      return say(T('unpacked', { what: made.length === 1 ? quote(base(made[0])) : archives(made.length) }), { action: undo })
    case 'pack':
      return say(T('packed', { what: quote(base(made[0] ?? '')) }), { action: undo })
    case 'recycle':
      return say(T('in_bin', { what: objects(end.report.files) }), { action: undo })
    case 'erase':
      return say(T('erased'))
    case 'test':
      return say(T('whole'))
    case 'undo':
      return say(T('undone'))
    case 'update':
      return say(T('updated'))
  }
}

export async function takeBack() {
  const { job, erase: lost } = await bridge.undo()
  if (job) return void run(Promise.resolve(job))
  // copies on a stick have no bin to go to
  askErase(lost.map((path) => ({ key: path, path, item: { name: base(path), dir: false, size: null, time: null } })), 'disk')
}

export const label = (j: Job) => T(`do_${j.kind === 'drag' ? 'open' : j.kind}`)

// ------------------------------------------------------------------ opening

export async function open(row: Row, how: { tab?: boolean } = {}) {
  const { item, path } = row
  if (tab().path === BIN) return void (app.quick = true)
  if (item.dir || kindOf(item) === 'archive') return void (how.tab ? openTab(path) : go(path))
  if (ext(item.name) === 'lnk') {
    const to = await bridge.follow(path)
    if (to && (await bridge.item(to).then((i) => i.dir, () => false))) return void (how.tab ? openTab(to) : go(to))
  }
  await bridge.open(path).catch((e) => e instanceof Trouble && say(because(e.why, item.name), { bad: true }))
}

export function openChosen() {
  const rows = tab().chosen
  if (rows.length === 1) return void open(rows[0])
  // several folders become several tabs
  for (const r of rows.slice(0, 15)) void open(r, { tab: true })
}

export async function obey(orders: Order[]) {
  for (const { path, unpack: out } of orders) {
    const up = parent(path)
    if (out && up) {
      await go(up, { select: [base(path)] })
      void run(bridge.unpack([path], null))
      continue
    }
    const item = await bridge.item(path).catch(() => null)
    const inside = item?.dir || (item && hasInside(item))
    const fresh = !tab().path || same(tab().path, path)
    if (inside && fresh) await go(path)
    else if (inside) openTab(path)
    else if (up) await go(up, { select: [base(path)] })
  }
}

// ------------------------------------------------------------------ work with files

const paths = (rows: Row[]) => rows.map((r) => r.path)

/** The folder the archive lies in. */
export const beside = () => parent(tab().archive?.file ?? '') ?? tab().path

export async function unpack(what: string[], to: string | null = null) {
  const t = tab()
  const [inside, from] = [!!t.archive, t.path]
  const end = await run(bridge.unpack(what, to))
  // whoever unpacks from the inside wants to see what came out
  const first = end?.report.made[0]
  if (inside && first && t === tab() && t.path === from) await go(parent(first)!, { select: end.report.made.map(base) })
}
export const takeOut = (rows: Row[], to = beside()) => run(bridge.bring(paths(rows), to, false), { look: to })
export const test = (what: string[]) => run(bridge.test(what))

export async function unpackTo(what: string[]) {
  const to = await bridge.pickFolder(tab().archive ? beside() : tab().path)
  if (to) await unpack(what, to)
}
export async function takeOutTo(rows: Row[]) {
  const to = await bridge.pickFolder(beside())
  if (to) await takeOut(rows, to)
}

export function askPack(rows: Row[]) {
  app.sheet = { kind: 'pack', paths: paths(rows), names: rows.map((r) => r.item.name) }
}
export function pack(what: string[], name: string, options: PackOptions) {
  save({ pack: { kind: options.kind, level: options.level } })
  return run(bridge.pack(what, tab().found ? parent(what[0])! : tab().path, name, options))
}

type From = 'disk' | 'archive' | 'bin'

export function askErase(rows: Row[], from: From = tab().path === BIN ? 'bin' : tab().archive ? 'archive' : 'disk') {
  if (rows.length) app.sheet = { kind: 'erase', rows, from }
}
export async function remove(rows: Row[], forever = false) {
  if (!rows.length) return
  const t = tab()
  if (t.archive && !t.archive.can_change) return say(T('read_only'), { bad: true })
  if (forever || t.path === BIN || t.archive || !(await bridge.hasBin(paths(rows)))) return askErase(rows)
  await recycle(paths(rows))
}
/** What the bin does not take is only deleted for good when that is wanted. */
async function recycle(what: string[]) {
  const end = await run(bridge.recycle(what))
  const big = new Set(end?.report.failed.filter((f) => f.why.kind === 'nobin').map((f) => f.name))
  if (!big.size) return
  const still = tab().rows.filter((r) => big.has(r.item.name) && what.some((p) => same(p, r.path)))
  if (still.length) askErase(still)
  else say(T('bin_small'), { bad: true })
}
export async function erase(rows: Row[], from: From) {
  if (from !== 'bin') return void (await run(bridge.erase(paths(rows))))
  await fromBin(bridge.binPurge(rows.map((r) => r.item.id!)))
}
async function fromBin(work: Promise<void>, good?: string) {
  await work.then(() => good && say(good), (e) => e instanceof Trouble && say(because(e.why, ''), { bad: true }))
  await reload()
}
export const restore = (rows: Row[]) => fromBin(bridge.binRestore(rows.map((r) => r.item.id!)), T('restored', { what: objects(rows.length) }))
export const emptyBin = () => fromBin(bridge.binEmpty(), T('bin_empty'))

export const canChange = () => {
  const t = tab()
  return t.path !== BIN && !!t.path && (!t.archive || t.archive.can_change)
}

export async function newFolder(name?: string) {
  const t = tab()
  if (!canChange()) return
  // an archive is written anew for every change, so it is asked for the name first
  if (t.archive && !name) return void (app.sheet = { kind: 'folder' })
  const end = await run(bridge.folder(t.path, name ?? T('new_folder')), { quiet: true })
  if (end && !end.error && !t.archive && t.focus) app.renaming = t.focus
}

export function startRename(rows = tab().chosen) {
  if (rows.length !== 1 || !canChange()) return
  app.renaming = rows[0].key
  reveal(tab(), rows[0].key)
}
export async function rename(row: Row, name: string) {
  app.renaming = null
  const clean = name.trim()
  if (!clean || clean === row.item.name) return
  // it is there under the new name at once, and goes back if that did not work
  const t = tab()
  const old = t.items
  if (!t.found) {
    t.items = t.items.map((i) => (i === row.item ? { ...i, name: clean } : i))
    t.selected = new Set([clean])
    t.focus = clean
  }
  const end = await run(bridge.rename(row.path, clean), { quiet: true })
  if (!end || end.error) {
    if (t.items.some((i) => i.name === clean) && !end) t.items = old
    await reload(t, [row.item.name])
  }
}

export async function copy(rows: Row[], cut = false) {
  if (!rows.length || tab().path === BIN) return
  if (cut && tab().archive && !tab().archive!.can_change) cut = false
  await bridge.copy(paths(rows), cut)
  app.cut = new Set(cut ? paths(rows) : [])
}
export async function paste() {
  if (!canChange()) return
  const to = tab().path
  app.cut = new Set()
  await run(bridge.paste(to))
}
export async function copyPath(rows: Row[]) {
  await bridge.copyPath(rows.length ? paths(rows) : [tab().path])
  say(T(rows.length > 1 ? 'paths_copied' : 'path_copied'))
}

export function bringTo(to: string, what: string[], moving: boolean) {
  if (to === BIN) return recycle(what)
  return run(bridge.bring(what, to, moving))
}

export async function putBack(one: { file: string; path: string }) {
  app.edited = app.edited.filter((e) => e !== one)
  await run(bridge.putBack(one.file, one.path))
}

export async function eject(path: string) {
  const drive = app.drives.find((d) => d.path === path)
  // nothing of ours may hold it
  for (const t of app.tabs) if (isIn(t.path, path)) await go(home(), { tab: t })
  await bridge.eject(path).then(
    () => say(app.drives.some((d) => d.path === path) ? T('drive_busy') : T('drive_safe', { name: drive ? driveName(drive) : T('d_fixed') })),
    (e) => e instanceof Trouble && say(because(e.why, drive ? driveName(drive) : ''), { bad: true }),
  )
}
export const home = () => (app.known.find((k) => k.kind === 'downloads') ?? app.known[0])?.path ?? app.drives[0]?.path

// ------------------------------------------------------------------ the sidebar

const placeOf = (path: string) => places().find((p) => same(p.path, path))

export function isAtSide(path: string): boolean {
  const place = placeOf(path)
  return (!!place && isListed(place)) || app.settings.pinned.some((p) => same(p, path))
}
export function putAtSide(path: string) {
  const place = placeOf(path)
  if (place) enlist(place.key, true)
  else save({ pinned: [...app.settings.pinned, path] })
}
/** Anything may go, and for a moment it can be brought back to where it was. */
export function takeFromSide(path: string) {
  const { pinned, unlisted } = app.settings
  const before = { pinned: [...pinned], unlisted: [...unlisted] }
  const place = placeOf(path)
  save({
    pinned: pinned.filter((p) => !same(p, path)),
    unlisted: place && isListed(place) ? [...unlisted, place.key] : [...unlisted],
  })
  say(T('side_gone', { name: title(path) }), { action: { label: T('bring_back'), run: () => save(before) } })
}

// ------------------------------------------------------------------ choosing

export function choose(key: string, how: { toggle?: boolean; range?: boolean } = {}) {
  const t = tab()
  if (how.range && t.anchor) {
    const keys = t.rows.map((r) => r.key)
    const [a, b] = [keys.indexOf(t.anchor), keys.indexOf(key)].sort((x, y) => x - y)
    t.selected = new Set([...(how.toggle ? t.selected : []), ...keys.slice(Math.max(0, a), b + 1)])
  } else if (how.toggle) {
    const next = new Set(t.selected)
    if (!next.delete(key)) next.add(key)
    t.selected = next
    t.anchor = key
  } else {
    t.selected = new Set([key])
    t.anchor = key
  }
  t.focus = key
}
export function chooseAll() {
  const t = tab()
  t.selected = new Set(t.rows.map((r) => r.key))
}
export function chooseNone() {
  const t = tab()
  t.selected = new Set()
  t.anchor = t.focus
}

let buffer = ''
let pause = 0
/** Typing letters goes to the first name that begins with them. */
export function typeAhead(letter: string) {
  const t = tab()
  clearTimeout(pause)
  pause = setTimeout(() => (buffer = ''), 900) as unknown as number
  buffer += letter.toLowerCase()
  const at = t.rows.findIndex((r) => r.key === t.focus)
  // the same letter again and again walks through the names
  const all = [...buffer].every((c) => c === buffer[0]) ? buffer[0] : buffer
  const from = all.length === 1 ? at + 1 : Math.max(0, at)
  const order = [...t.rows.slice(from), ...t.rows.slice(0, from)]
  const hit = order.find((r) => r.item.name.toLowerCase().startsWith(all))
  if (hit) {
    choose(hit.key)
    reveal(t)
  }
}

// ------------------------------------------------------------------ menus

export function itemMenu(rows: Row[]): Entry[] {
  const t = tab()
  const one = rows.length === 1 ? rows[0] : null
  const list = paths(rows)
  if (t.path === BIN) {
    return [
      { label: T('bin_back'), run: () => void restore(rows) },
      { line: true },
      { label: T('erase_dots'), danger: true, run: () => askErase(rows) },
    ]
  }
  const archives = rows.every((r) => kindOf(r.item) === 'archive')
  const change = canChange()
  const places = rows.every((r) => r.item.dir || kindOf(r.item) === 'archive')
  return [
    { label: T('open'), keys: 'Enter', run: () => (one ? void open(one) : openChosen()) },
    ...(places ? [{ label: T(rows.length > 1 ? 'open_tabs' : 'open_tab'), run: () => rows.forEach((r) => openTab(r.path, rows.length === 1)) }] : []),
    ...(one && !one.item.dir && kindOf(one.item) !== 'archive' && hasInside(one.item) ? [{ label: T('look_inside'), run: () => void go(one.path) }] : []),
    ...(one && !one.item.dir ? [{ label: T('open_with'), run: () => void bridge.open(one.path, true).catch(() => {}) }] : []),
    ...(one ? [{ label: T('quick'), keys: T('key_space'), run: () => (app.quick = true) }] : []),
    { line: true },
    ...(t.archive
      ? [
          { label: T('take_out'), run: () => void takeOut(rows) },
          { label: T('take_to'), run: () => void takeOutTo(rows) },
        ]
      : archives
        ? [
            { label: T('unpack'), run: () => void unpack(list) },
            { label: T('unpack_to'), run: () => void unpackTo(list) },
            { label: T('test'), run: () => void test(list) },
          ]
        : []),
    ...(t.archive ? [] : [{ label: T('pack_dots'), run: () => askPack(rows) }]),
    { line: true },
    ...(change ? [{ label: T('cut'), keys: 'Ctrl+X', run: () => void copy(rows, true) }] : []),
    { label: T('copy'), keys: 'Ctrl+C', run: () => void copy(rows) },
    ...(t.archive ? [] : [{ label: T('copy_path'), keys: 'Ctrl+Shift+C', run: () => void copyPath(rows) }]),
    { line: true },
    ...(one && change ? [{ label: T('rename'), keys: 'F2', run: () => startRename(rows) }] : []),
    ...(one?.item.dir && !t.archive ? [isAtSide(one.path) ? { label: T('side_off'), run: () => takeFromSide(one.path) } : { label: T('side_on'), run: () => putAtSide(one.path) }] : []),
    ...(change ? [{ label: T(t.archive ? 'delete_in' : 'delete'), keys: 'Del', danger: true, run: () => void remove(rows) }] : []),
    ...(t.archive || t.found
      ? t.found && one
        ? [{ line: true }, { label: T('reveal'), run: () => void go(parent(one.path)!, { select: [one.item.name] }) }]
        : []
      : [
          { line: true },
          ...(one ? [{ label: T('properties'), keys: 'Alt+Enter', run: () => bridge.properties(one.path) }] : []),
          { label: T('win_menu'), at: true, run: (x: number, y: number) => bridge.systemMenu(list, x, y) },
        ]),
  ]
}

export function sortEntries(): Entry[] {
  const { sort, descending } = tab().look
  const all: [Sort, Key][] = [['name', 'by_name'], ['time', 'by_date'], ['size', 'by_size'], ['kind', 'by_kind']]
  return all.map(([value, text]) => ({ label: T(text), checked: sort === value, run: () => sortBy(value, sort === value ? !descending : undefined) }))
}
export function sortBy(sort: Sort, descending?: boolean) {
  setLook({ sort, descending: descending ?? (sort === 'time' || sort === 'size') })
}

export async function placeMenu(): Promise<Entry[]> {
  const t = tab()
  const can = await bridge.canPaste()
  if (t.path === BIN) return [{ label: T('empty_bin_dots'), danger: true, disabled: !t.items.length, run: () => (app.sheet = { kind: 'empty' }) }]
  return [
    ...(canChange()
      ? [
          { label: T(t.archive ? 'new_folder_dots' : 'new_folder'), keys: 'Ctrl+Shift+N', run: () => void newFolder() },
          { label: T('paste'), keys: 'Ctrl+V', disabled: !can, run: () => void paste() },
          { line: true },
        ]
      : []),
    { label: T('all'), keys: 'Ctrl+A', disabled: !t.rows.length, run: chooseAll },
    { line: true },
    { title: true, label: T('arrange') },
    ...sortEntries(),
    { line: true },
    { label: T('s_hidden'), checked: app.settings.hidden, run: () => save({ hidden: !app.settings.hidden }) },
    ...(t.archive
      ? []
      : [
          { line: true },
          { label: T('properties'), run: () => bridge.properties(t.path) },
          { label: T('win_menu'), at: true, run: (x: number, y: number) => bridge.systemMenu([t.path], x, y) },
        ]),
  ]
}

// ------------------------------------------------------------------ dragging

/** Where it can be dropped is written on the elements themselves. */
const under = (x: number, y: number) =>
  document.elementFromPoint(x / devicePixelRatio, y / devicePixelRatio)?.closest<HTMLElement>('[data-drop]')?.dataset.drop ?? null

let sent = ''
let opening = 0

function land(target: string | null) {
  const d = app.drag
  if (!d) return
  const from = d.files[0] ?? null
  let to = target
  if (to) {
    const inside = d.files.some((f) => isIn(to!, f))
    const own = d.files.every((f) => parent(f) !== null && same(parent(f)!, to!))
    // a folder does not go into itself, and nothing goes where it is already
    if (inside || own) to = null
  }
  if (d.target !== to) {
    d.target = to
    clearTimeout(opening)
    // a folder opens when one waits over it
    if (to && to !== tab().path && to !== BIN) opening = setTimeout(() => app.drag?.target === to && void go(to!), 1100) as unknown as number
  }
  const news = `${from}>${to}`
  if (news !== sent) {
    sent = news
    // the bin takes everything away from its disk
    bridge.landing(from, to === BIN ? from : to)
  }
}

export function dragNews({ what, about }: DragNews) {
  if (what === 'enter') {
    app.drag = { files: app.drag?.own ? app.drag.files : about.files, own: !!app.drag?.own, target: null, effect: 'none' }
    sent = ''
    land(under(about.x, about.y))
  } else if (what === 'over' && app.drag) {
    land(under(about.x, about.y))
    app.drag.effect = about.effect
  } else if (what === 'leave') {
    clearTimeout(opening)
    if (app.drag?.own) app.drag.target = null
    else app.drag = null
  } else if (what === 'drop' && app.drag) {
    clearTimeout(opening)
    const { target, files: list } = app.drag
    app.drag = null
    if (target && about.effect !== 'none') void bringTo(target, list, about.effect === 'move')
  }
}

/** Dragged out of the window, or dropped somewhere in it: it is over. */
export function dragged() {
  if (app.drag?.own) app.drag = null
  void reload()
}

export function dragOut(rows: Row[], picture: [number, number, number, number, string] | null) {
  if (tab().path === BIN) return
  app.drag = { files: paths(rows), own: true, target: null, effect: 'none' }
  bridge.drag(paths(rows), picture)
}

// ------------------------------------------------------------------ news from the program

export function listen() {
  bridge.on('jobs', (jobs) => (app.jobs = jobs.filter((j) => !over.has(j.id))))
  bridge.on('finished', finished)
  bridge.on('ask', (q: Question) => app.questions.push(q))
  bridge.on('unask', (id) => (app.questions = app.questions.filter((q) => q.id !== id)))
  bridge.on('found', ({ id, items }) => {
    const t = app.tabs.find((x) => x.search === id)
    if (t?.found) t.found = [...t.found, ...items]
  })
  bridge.on('opening', ({ id, done, total }) => {
    const t = app.tabs.find((x) => x.request === id)
    if (t) t.waiting = { done, total }
  })
  bridge.on('changed', (list) => {
    for (const t of app.tabs) {
      const own = t.archive ? parent(t.archive.file) : t.path
      if (own && list.some((p) => same(p, own))) void reload(t)
    }
  })
  bridge.on('drives', (drives) => {
    const gone = app.drives.filter((d) => !drives.some((n) => n.path === d.path))
    app.drives = drives
    forgetSticks(drives)
    for (const t of app.tabs) if (gone.some((d) => isIn(t.path, d.path))) void go(home(), { tab: t })
  })
  bridge.on('bin', (state) => {
    app.bin = state
    if (tab()?.path === BIN) void reload()
  })
  bridge.on('orders', (orders) => void obey(orders))
  bridge.on('edited', (one) => {
    if (!app.edited.some((e) => e.path === one.path)) app.edited.push(one)
  })
  bridge.on('drag', dragNews)
  bridge.on('dragged', dragged)
  bridge.on('locked', () => say(T('locked_drag'), { bad: true }))
  bridge.on('old', (list) => {
    // asked once more while it is still being thought about
    if (app.sheet?.kind === 'old') app.sheet = { kind: 'old', list }
    else app.old = list
  })
  bridge.on('closing', () => (app.sheet = { kind: 'closing' }))
  // whoever pressed the cross does not expect the music to go on
  bridge.on('collapsed', () => document.querySelectorAll<HTMLMediaElement>('video, audio').forEach((m) => m.pause()))
  bridge.on('ping', (n) => bridge.pong(n))
}

export function answer(q: Question, value: unknown) {
  app.questions = app.questions.filter((x) => x.id !== q.id)
  bridge.answer(q.id, value)
}

export const stemOf = (name: string, dir: boolean) => split(name, dir)[0]
export { base, bytes, crumbs, hush, isWebImage, join, title }
