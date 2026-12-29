export type RGB = [number, number, number]
export interface Paint {
  void: RGB
  facets: RGB[]
  major: RGB
  ink: RGB
  sig: RGB[]
}

const hex = (v: string): RGB => {
  const s = v.trim().replace('#', '')
  return [0, 2, 4].map((i) => parseInt(s.slice(i, i + 2), 16)) as RGB
}

/** The colours of the page, for what is drawn on a canvas. */
export function paint(of: Element): Paint {
  const css = getComputedStyle(of)
  const get = (name: string) => hex(css.getPropertyValue(`--${name}`))
  return {
    void: get('void'),
    facets: ['facet-1', 'facet-2', 'facet-3', 'facet-4'].map(get),
    major: get('major'),
    ink: get('ink'),
    sig: ['sig-0', 'sig-1', 'sig-2', 'sig-3'].map(get),
  }
}

export const css = ([r, g, b]: RGB, a = 1) => `rgb(${r.toFixed(0)} ${g.toFixed(0)} ${b.toFixed(0)} / ${a})`
export const mix = (a: RGB, b: RGB, k: number): RGB => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
