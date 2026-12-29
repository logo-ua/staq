import type { Language } from '../dash/speech.svelte'

export interface Item {
  name: string
  dir: boolean
  size: number | null
  /** Milliseconds since 1970. */
  time: number | null
  hidden?: boolean
  locked?: boolean
  cloud?: boolean
  link?: boolean
  /** The folder it is in, for things that were found or lie in the bin. */
  folder?: string
  /** What the bin calls it. */
  id?: string
}

export interface About {
  file: string
  format: string
  can_change: boolean
  hurt: boolean
  comment: string | null
  files: number
  size: number
}

export interface Listing {
  path: string
  items: Item[]
  archive: About | null
}

export interface Known {
  kind: 'downloads' | 'desktop' | 'documents' | 'pictures' | 'music' | 'videos' | 'home' | 'onedrive'
  path: string
}

export interface Drive {
  path: string
  label: string
  kind: 'fixed' | 'removable' | 'network' | 'optical'
  free: number
  total: number
}

export interface Binned {
  id: string
  name: string
  from: string
  dir: boolean
  size: number | null
  gone: number | null
}

export type View = 'list' | 'grid'
export type Sort = 'name' | 'time' | 'size' | 'kind'
export interface Look {
  view: View
  sort: Sort
  descending: boolean
}

export type PackKind = 'zip' | 'rar' | '7z' | 'tar' | 'tar.gz' | 'tar.xz'
export type Level = 'none' | 'fast' | 'normal' | 'best'
export interface PackOptions {
  kind: PackKind
  level: Level
  password: string | null
  hide: boolean
  part: number | null
}

export interface Settings {
  language: Language
  look: Look
  looks: Record<string, Look>
  hidden: boolean
  last: boolean
  folder: string | null
  pinned: string[]
  /** What was taken away from the sidebar: a kind of folder, a disk, the bin. */
  unlisted: string[]
  /** How the user has arranged the sidebar; empty as long as he has not. */
  order: string[]
  /** What has been in Downloads for a month goes to the bin. */
  sweep: boolean
  pack: { kind: PackKind; level: Level }
  greeted: boolean
}

export interface Order {
  path: string
  unpack: boolean
}

export interface Boot {
  version: string
  settings: Settings
  known: Known[]
  drives: Drive[]
  orders: Order[]
  archives: string[]
  engine: boolean
}

/** What went wrong: a word the window knows, and the words of the system. */
export interface Why {
  kind: string
  text: string
}

export type JobKind =
  | 'copy' | 'move' | 'erase' | 'recycle' | 'sweep' | 'unpack' | 'pack' | 'test' | 'rename' | 'folder' | 'open' | 'drag' | 'undo' | 'update'

export interface Job {
  id: number
  kind: JobKind
  done: number
  total: number
  files: number
  of: number
  now: string
  asking: boolean
}

export interface Report {
  made: string[]
  failed: { name: string; why: Why }[]
  hurt: string[]
  skipped: number
  files: number
}

export interface End {
  id: number
  kind: JobKind
  report: Report
  error: Why | null
  undo: boolean
}

export interface Side {
  dir: boolean
  size: number | null
  time: number | null
}

export type Question = { id: number; job: number } & (
  | { kind: 'password'; about: { name: string; wrong: boolean } }
  | { kind: 'clash'; about: { name: string; folder: string; new: Side; old: Side; many: boolean } }
  | { kind: 'trouble'; about: { name: string; why: Why; many: boolean } }
)

export type Effect = 'none' | 'copy' | 'move' | 'link'

export type DragNews =
  | { what: 'enter'; about: { files: string[]; x: number; y: number } }
  | { what: 'over'; about: { x: number; y: number; effect: Effect } }
  | { what: 'leave'; about: null }
  | { what: 'drop'; about: { files: string[]; effect: Effect; x: number; y: number } }

export interface Old {
  name: string
  dir: boolean
  size: number
  /** Seconds since 1970. */
  since: number
}

export interface Events {
  found: { id: number; items: Item[] }
  opening: { id: number; done: number; total: number }
  jobs: Job[]
  finished: End
  ask: Question
  unask: number
  changed: string[]
  drives: Drive[]
  bin: [number, number]
  orders: Order[]
  edited: { file: string; path: string }
  drag: DragNews
  dragged: Effect
  /** Somebody tried to drag out what is under a password. */
  locked: null
  /** Somebody wants to leave while there is work going on. */
  closing: null
  /** All this has been in Downloads for more than a month, and may go. */
  old: Old[]
  /** The window was put down on the taskbar instead of being closed. */
  collapsed: null
  /** The program wonders whether the page is alive. */
  ping: number
}
