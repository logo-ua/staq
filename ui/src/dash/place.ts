import { isRtl } from './speech.svelte'

/** Where a menu ends that hangs on a button: for `alignEnd`. */
export function below(button: EventTarget | null, gap = 6): [number, number] {
  const r = (button as HTMLElement).getBoundingClientRect()
  return [isRtl() ? r.left : r.right, r.bottom + gap]
}
