import { css, mix, paint } from '../dash/colour'
import { glyphImage } from './glyphs'
import { kindOf } from './kinds'
import { ext } from './path'
import type { Row } from './state.svelte'

/** Draws what hangs under the pointer while files are dragged: a sign, the name,
 *  and how many there are. */
export function dragPicture(rows: Row[]): [number, number, number, number, string] | null {
  const scale = devicePixelRatio
  const canvas = document.createElement('canvas')
  const g = canvas.getContext('2d')
  if (!g) return null
  const { void: night, facets, major, ink, sig } = paint(document.documentElement)
  const type = (size: number, weight: number) => `${weight} ${size * scale}px 'Exo 2 Variable', 'Segoe UI', sans-serif`
  /** A plate with two of its corners cut. */
  const plate = (x: number, y: number, w: number, h: number, cut: number) => {
    g.beginPath()
    g.moveTo(x + cut, y)
    g.lineTo(x + w, y)
    g.lineTo(x + w, y + h - cut)
    g.lineTo(x + w - cut, y + h)
    g.lineTo(x, y + h)
    g.lineTo(x, y + cut)
    g.closePath()
  }
  g.font = type(14, 500)
  let name = rows[0].item.name
  if (name.length > 34) name = `${name.slice(0, 22)}…${name.slice(-10)}`
  const text = g.measureText(name).width
  const badge = rows.length > 1 ? String(rows.length) : ''
  g.font = type(12.5, 650)
  const count = badge ? Math.max(24 * scale, g.measureText(badge).width + 14 * scale) : 0
  const m = 9 * scale
  const h = 38 * scale
  const w = 44 * scale + text + (count ? count + 12 * scale : 0) + 16 * scale
  canvas.width = Math.ceil(w + 2 * m)
  canvas.height = Math.ceil(h + 2 * m)
  g.shadowColor = css(sig[0], 0.75)
  g.shadowBlur = 9 * scale
  const ground = g.createLinearGradient(m, 0, m + w, 0)
  ground.addColorStop(0, css(mix(facets[3], sig[0], 0.25)))
  ground.addColorStop(1, css(mix(facets[1], night, 0.2)))
  g.fillStyle = ground
  plate(m, m, w, h, 11 * scale)
  g.fill()
  g.shadowColor = 'transparent'
  g.strokeStyle = css(mix(major, sig[2], 0.5))
  g.lineWidth = scale
  g.stroke()
  const image = glyphImage(kindOf(rows[0].item), ext(rows[0].item.name))
  if (image.complete && image.naturalWidth) g.drawImage(image, m + 11 * scale, m + 7 * scale, 24 * scale, 24 * scale)
  g.font = type(14, 500)
  g.textBaseline = 'middle'
  g.fillStyle = css(ink)
  g.fillText(name, m + 44 * scale, m + h / 2 + scale)
  if (badge) {
    const x = m + w - count - 11 * scale
    g.fillStyle = css(sig[2])
    plate(x, m + h / 2 - 10 * scale, count, 20 * scale, 6 * scale)
    g.fill()
    g.fillStyle = css(night)
    g.font = type(12.5, 650)
    g.textAlign = 'center'
    g.fillText(badge, x + count / 2, m + h / 2 + scale)
  }
  const data = g.getImageData(0, 0, canvas.width, canvas.height).data
  let plain = ''
  for (let i = 0; i < data.length; i += 0x8000) plain += String.fromCharCode(...data.subarray(i, i + 0x8000))
  // the pointer is a little to the left of the sign, so that the name can be read
  return [canvas.width, canvas.height, Math.round(4 * scale), Math.round(6 * scale), btoa(plain)]
}

/** The first drag must not find an empty sign. */
export function warmUp(rows: Row[]) {
  for (const r of rows.slice(0, 60)) glyphImage(kindOf(r.item), ext(r.item.name))
}
