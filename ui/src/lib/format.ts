import { when } from '../dash/speech.svelte'
import { many, T } from './i18n.svelte'

export { bytes, duration, num } from '../dash/speech.svelte'

const clock: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' }

/** «сьогодні, 14:05», «12 травня, 9:30», «3 бер. 2024» */
export function date(ms: number, now = Date.now()): string {
  const d = new Date(ms)
  const today = new Date(now)
  today.setHours(0, 0, 0, 0)
  const days = Math.floor((today.getTime() - new Date(d).setHours(0, 0, 0, 0)) / 86_400_000 + 0.5)
  if (days === 0) return T('today', { time: when(d, clock) })
  if (days === 1) return T('yesterday', { time: when(d, clock) })
  if (d.getFullYear() === today.getFullYear()) return `${when(d, { day: 'numeric', month: 'long' })}, ${when(d, clock)}`
  return when(d, { day: 'numeric', month: 'short', year: 'numeric' })
}
/** The day alone. */
export const day = (ms: number) =>
  when(ms, { day: 'numeric', month: 'long', year: new Date(ms).getFullYear() === new Date().getFullYear() ? undefined : 'numeric' })
export const fullDate = (ms: number) => when(ms, { day: 'numeric', month: 'long', year: 'numeric', ...clock })

export const files = (n: number) => many('files', n)
export const objects = (n: number) => many('objects', n)
export const archives = (n: number) => many('archives', n)
