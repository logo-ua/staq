/**
 * Says whether something glides to its new place or is simply drawn there. Only a
 * distance that can be seen is worth it: gliding takes a frame sixty times a second,
 * and a download goes on for hours.
 */
export function glider(least: number, ms: number): (now: number) => boolean {
  let before = NaN
  let until = 0
  return (now) => {
    const time = performance.now()
    if (Math.abs(now - before) > least) until = time + ms
    before = now
    return time < until
  }
}
