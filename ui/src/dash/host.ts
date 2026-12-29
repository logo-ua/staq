import type { Visit } from './maker'

/** Words that every program has, see dash/words/common.txt. */
export type Common = 'menu' | 'minimize' | 'maximize' | 'restore' | 'close' | 'language' | 'about' | 'version' | 'site' | 'licenses' | 'tagline' | 'settings' | 'quit'

/** What the shared parts ask of the program they stand in. */
export interface Host {
  name: string
  t: (key: Common, holes?: Record<string, string | number>) => string
  /** Moves the window by an empty stretch of it. */
  grab: (e: MouseEvent) => void
  minimize: () => void
  /** Missing where the window has only one size. */
  toggleMaximize?: () => void
  close: () => void
  visit: (what: Visit) => void
  licenses: () => void
}
export const host = {} as Host
export const settle = (h: Host) => void Object.assign(host, h)
