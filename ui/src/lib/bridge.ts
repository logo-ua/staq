import { convertFileSrc, invoke, type InvokeArgs } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { Visit } from '../dash/maker'
import type { Binned, Boot, Events, Item, Listing, PackOptions, Settings, Why } from './types'

/** Everything the page asks of the program around it. */
export interface Bridge {
  boot(): Promise<Boot>
  /** The first picture is ready, the window may appear. */
  painted(): void
  saveSettings(settings: Settings): Promise<void>
  on<K extends keyof Events>(event: K, then: (about: Events[K]) => void): void

  list(path: string, id: number): Promise<Listing>
  item(path: string): Promise<Item>
  /** Bytes and files. */
  measure(paths: string[], id: number): Promise<[number, number] | null>
  /** The findings arrive as events. */
  search(root: string, text: string, hidden: boolean, id: number): Promise<void>
  stop(id: number): void
  watch(paths: string[]): void
  lookText(path: string): Promise<{ text: string; more: boolean } | null>
  kind(path: string): Promise<string | null>
  /** Addresses the page can show: the file itself, and a small picture of it. */
  url(path: string, of?: Pick<Item, 'time' | 'size'>): string
  thumb(path: string, size: number, how?: { icon?: boolean; time?: number | null }): string

  open(path: string, choose?: boolean): Promise<void>
  follow(path: string): Promise<string | null>
  properties(path: string): void
  systemMenu(paths: string[], x: number, y: number): void
  eject(path: string): Promise<void>

  // these return the number of a job
  bring(paths: string[], to: string, moving: boolean): Promise<number>
  erase(paths: string[]): Promise<number>
  recycle(paths: string[]): Promise<number>
  unpack(paths: string[], to: string | null): Promise<number>
  pack(paths: string[], folder: string, name: string, options: PackOptions): Promise<number>
  test(paths: string[]): Promise<number>
  rename(path: string, name: string): Promise<number>
  folder(parent: string, name: string): Promise<number>
  putBack(file: string, path: string): Promise<number>
  paste(to: string): Promise<number>
  /** Things that would be gone for good are not taken back, but returned to be asked about. */
  undo(): Promise<{ job: number; erase: string[] }>
  /** What has been in Downloads from before goes now, or stays for another month. */
  sweepAgree(now: boolean): void
  /** Brings back what went from there the last time. */
  sweepBack(): Promise<number>
  cancel(job: number): void
  answer(id: number, answer: unknown): void

  hasBin(paths: string[]): Promise<boolean>
  copy(paths: string[], cut: boolean): Promise<void>
  canPaste(): Promise<boolean>
  copyPath(paths: string[]): Promise<void>
  landing(from: string | null, to: string | null): void
  drag(paths: string[], picture: [number, number, number, number, string] | null): void

  bin(): Promise<Binned[]>
  binRestore(ids: string[]): Promise<void>
  binPurge(ids: string[]): Promise<void>
  binEmpty(): Promise<void>

  pickFolder(current: string | null): Promise<string | null>
  defaultApps(): Promise<void>
  licenses(): Promise<void>
  /** Goes to the place of the maker. */
  visit(what: Visit): Promise<void>
  /** Asks first when there is work going on, unless it is to be now. */
  quit(now: boolean): void
  pong(n: number): void
  /** Into the diary, for the day something goes wrong. */
  note(text: string): void
  minimize(): void
  toggleMaximize(): void
  /** Puts it down on the taskbar: one window is always open. */
  close(): void
  grab(): void
  onWindow(then: (w: { maximized?: boolean; focused?: boolean }) => void): void
}

/** An error in the words of the program. */
export class Trouble extends Error {
  constructor(readonly why: Why) {
    super(why.kind)
  }
}

async function call<T>(command: string, args?: InvokeArgs): Promise<T> {
  try {
    return await invoke<T>(command, args)
  } catch (e) {
    const why = e as Why
    throw new Trouble(why?.kind ? why : { kind: 'internal', text: String(e) })
  }
}

function tauri(): Bridge {
  const win = getCurrentWindow()
  return {
    boot: () => call('boot'),
    painted: () => void call('painted'),
    saveSettings: (settings) => call('save_settings', { settings }),
    on: (event, then) => void listen(event, (e) => then(e.payload as never)),
    list: (path, id) => call('list', { path, id }),
    item: (path) => call('item', { path }),
    measure: (paths, id) => call('measure', { paths, id }),
    search: (root, text, hidden, id) => call('search', { root, text, hidden, id }),
    stop: (id) => void call('stop', { id }),
    watch: (paths) => void call('watch', { paths }),
    lookText: (path) => call('look_text', { path }),
    kind: (path) => call('kind', { path }),
    // the time makes the address new when the file is
    url: (path, of) => `${convertFileSrc(path, 'look')}?t=${of?.time ?? 0}.${of?.size ?? 0}`,
    thumb: (path, size, { icon, time } = {}) => `${convertFileSrc(path, 'thumb')}?s=${size}${icon ? '&i=1' : ''}&t=${time ?? 0}`,
    open: (path, choose = false) => call('open', { path, with: choose }),
    follow: (path) => call('follow', { path }),
    properties: (path) => void call('properties', { path }),
    systemMenu: (paths, x, y) => void call('system_menu', { paths, x, y }),
    eject: (path) => call('eject', { path }),
    bring: (paths, to, moving) => call('bring', { paths, to, moving }),
    erase: (paths) => call('erase', { paths }),
    recycle: (paths) => call('recycle', { paths }),
    unpack: (paths, to) => call('unpack', { paths, to }),
    pack: (paths, folder, name, options) => call('pack', { paths, folder, name, options }),
    test: (paths) => call('test', { paths }),
    rename: (path, name) => call('rename', { path, name }),
    folder: (parent, name) => call('folder', { parent, name }),
    putBack: (file, path) => call('put_back', { file, path }),
    paste: (to) => call('paste', { to }),
    undo: () => call('undo'),
    sweepAgree: (now) => void call('sweep_agree', { now }),
    sweepBack: () => call('sweep_back'),
    cancel: (job) => void call('cancel', { job }),
    answer: (id, answer) => void call('answer', { id, answer }),
    hasBin: (paths) => call('has_bin', { paths }),
    copy: (paths, cut) => call('copy', { paths, cut }),
    canPaste: () => call('can_paste'),
    copyPath: (paths) => call('copy_path', { paths }),
    landing: (from, to) => void call('landing', { from, to }),
    drag: (paths, picture) => void call('drag', { paths, picture }),
    bin: () => call('bin'),
    binRestore: (ids) => call('bin_restore', { ids }),
    binPurge: (ids) => call('bin_purge', { ids }),
    binEmpty: () => call('bin_empty'),
    pickFolder: (current) => call('pick_folder', { current }),
    defaultApps: () => call('default_apps'),
    licenses: () => call('licenses'),
    visit: (what) => call('visit', { what }),
    quit: (now) => void call('quit', { now }),
    pong: (n) => void call('pong', { n }),
    note: (text) => void invoke('note', { text }).catch(() => {}),
    minimize: () => void win.minimize(),
    toggleMaximize: () => void win.toggleMaximize(),
    close: () => void win.close(),
    grab: () => void win.startDragging(),
    onWindow: (then) => {
      void win.onResized(async () => then({ maximized: await win.isMaximized() }))
      void win.onFocusChanged((e) => then({ focused: e.payload }))
    },
  }
}

export const bridge: Bridge = __DEMO__ ? (await import('./mock')).mock() : tauri()
