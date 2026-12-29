import { bridge } from './bridge'

/** Lets an empty stretch of the window move it, like a title bar. */
export function grab(e: MouseEvent) {
  if (e.button !== 0 || (e.target as HTMLElement).closest('button, input, .seg, [data-drop]')) return
  e.preventDefault()
  if (e.detail === 2) bridge.toggleMaximize()
  else if (e.detail === 1) bridge.grab()
}
