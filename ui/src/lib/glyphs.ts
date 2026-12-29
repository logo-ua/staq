import type { Kind } from './kinds'

/** Colours that several signs share; put into the page once. */
export const defs = `<defs>
<linearGradient id="g-back" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#4353dc"/><stop offset="1" stop-color="#232c86"/></linearGradient>
<linearGradient id="g-front" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#6785ff"/><stop offset="1" stop-color="#3f4ee0"/></linearGradient>
<linearGradient id="g-edge" x1="0" y1="0" x2="1" y2="0"><stop stop-color="#87a6ff"/><stop offset=".5" stop-color="#eef5ff"/><stop offset="1" stop-color="#87a6ff"/></linearGradient>
<linearGradient id="g-sheet" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#263069"/><stop offset="1" stop-color="#121840"/></linearGradient>
<linearGradient id="g-top" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#e2eeff"/><stop offset="1" stop-color="#8fb2ff"/></linearGradient>
<linearGradient id="g-mid" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#86a4ff"/><stop offset="1" stop-color="#5266f5"/></linearGradient>
<linearGradient id="g-low" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#4c5ce6"/><stop offset="1" stop-color="#2c379f"/></linearGradient>
</defs>`

/** Bright enough for a dark window, and apart from each other. */
const tints: Partial<Record<Kind, string>> = {
  pdf: '#ff7a86',
  doc: '#6fb1ff',
  sheet: '#5fe0a2',
  slides: '#ffb35c',
  text: '#b4c4e6',
  code: '#5fdcff',
  audio: '#d993ff',
  font: '#dfe9ff',
  book: '#58dccb',
  other: '#8d9dc8',
}

/** The front is the same on both sides: four faces meet along a short edge in its middle. */
const folder = `
<path d="M5 30V12.500L8.500 9h10l4.500 4.500h16.500L43 17v13z" fill="url(#g-back)"/>
<path d="M3.500 23 7 19.500h34l3.500 3.500-2.300 14-3.500 3.500H9.300L5.800 37z" fill="url(#g-front)"/>
<path d="M7 19.500h34L29 28H19z" fill="#fff" fill-opacity=".2"/>
<path d="M19 28h10l9.700 12.500H9.300z" fill="#0b1040" fill-opacity=".22"/>
<path d="M3.500 23 7 19.500h34l3.500 3.500" fill="none" stroke="url(#g-edge)" stroke-width="1.300"/>`

/** Three plates, one on top of the other: the sign of the program itself. */
const box = `
<path d="M24 27.500 43 35 24 43.500 5 35z" fill="url(#g-low)"/>
<path d="M24 18.500 43 26 24 34.500 5 26z" fill="#0a0e27"/>
<path d="M24 17 43 24.500 24 33 5 24.500z" fill="url(#g-mid)"/>
<path d="M24 7.500 43 15 24 23.500 5 15z" fill="#0a0e27"/>
<path d="M24 5 43 12.500 24 21 5 12.500z" fill="url(#g-top)"/>
<path d="M24 5 43 12.500 24 14z" fill="#fff" fill-opacity=".42"/>
<path d="M5 12.500 24 14v7z" fill="#22308f" fill-opacity=".16"/>`

const paper = `
<path d="M10.500 7 13 4.500h16.500L39 14v26.500L36.500 43H13l-2.500-2.500z" fill="url(#g-sheet)" stroke="#5c6db4" stroke-width="1.100"/>
<path d="M29.500 4.500V14H39z" fill="#5c6db4" fill-opacity=".62"/>`

function sheet(kind: Kind, label: string, small: boolean): string {
  const tint = tints[kind] ?? tints.other!
  if (kind === 'audio') {
    return `${paper}<path d="M20.500 33.500V20.300l12-2.600v12.600" fill="none" stroke="${tint}" stroke-width="2.200"/><path d="M20.500 30.200l-3.600 1.200-1.400 3.100 1.900 1.900 3.100-1.200zM32.500 27l-3.600 1.200-1.400 3.100 1.900 1.900 3.100-1.200z" fill="${tint}"/>`
  }
  if (kind === 'font') {
    return `${paper}<text x="24.700" y="34.500" text-anchor="middle" font-family="Exo 2 Variable, Segoe UI, sans-serif" font-size="17" font-weight="500" fill="${tint}">Аа</text>`
  }
  if (small || !label) {
    const mark =
      kind === 'sheet'
        ? `<path d="M16 20.500h17.500V36H16z" fill="none" stroke="${tint}" stroke-width="2"/><path d="M16 25.700h17.500M16 30.900h17.500M22.500 20.500V36" stroke="${tint}" stroke-width="1.700"/>`
        : kind === 'slides'
          ? `<path d="M16 20.500h17.500v10.700H16zM24.700 31.200v5.300" fill="none" stroke="${tint}" stroke-width="2.200"/>`
          : kind === 'code'
            ? `<path d="m21 21.500-5.200 6 5.200 6m7.500-12 5.200 6-5.200 6" fill="none" stroke="${tint}" stroke-width="2.500"/>`
            : kind === 'pdf'
              ? `<path d="M17.500 21.500h16l-2.500 13h-16z" fill="${tint}"/>`
              : kind === 'other'
                ? ''
                : `<path d="M16 21.500h17.500M16 27.500h17.500M16 33.500h10.500" stroke="${tint}" stroke-width="2.400"/>`
    return paper + mark
  }
  const text = label.toUpperCase()
  // an unknown font is a little wider than ours
  return `${paper}<path d="M16 17.500h9M16 22h17.500" stroke="#8fa3da" stroke-opacity=".55" stroke-width="1.700"/>
<text x="15.700" y="34.300" font-family="Exo 2 Variable, Segoe UI, sans-serif" font-size="${text.length > 3 ? 7.1 : 9.2}" font-weight="650" fill="${tint}">${text}</text>
<path d="M16.700 37.200h17.500l-.700 2H16z" fill="${tint}"/>`
}

const frame = 'M4.500 12.500 8 9h32l3.500 3.500v23L40 39H8l-3.500-3.500z'
const picture = `
<path d="${frame}" fill="url(#g-sheet)"/>
<path d="M4.500 32.500 15.500 21l9 9.500 6-5.500 13 11.500L40 39H8l-3.500-3.500z" fill="url(#g-low)"/>
<path d="M15.500 21l9 9.500L17 39H8l-3.500-3.500v-3z" fill="url(#g-mid)"/>
<circle cx="33" cy="17.800" r="4.800" fill="#b1d1fd" fill-opacity=".3"/><circle cx="33" cy="17.800" r="2.500" fill="#fff"/>
<path d="${frame}" fill="none" stroke="#5c6db4" stroke-width="1.100"/>`

const film = `
<path d="${frame}" fill="url(#g-sheet)"/>
<path d="M4.500 12.500 8 9h32l3.500 3.500L24 24z" fill="#5266f5" fill-opacity=".28"/>
<path d="M19.500 16.500 32 24l-12.500 7.500z" fill="url(#g-top)"/>
<path d="${frame}" fill="none" stroke="#5c6db4" stroke-width="1.100"/>`

const program = `
<path d="M6 13.500 9.500 10h29l3.500 3.500V35l-3.500 3.500h-29L6 35z" fill="url(#g-sheet)" stroke="#5c6db4" stroke-width="1.100"/>
<path d="M6 17.500v-4L9.500 10h29l3.500 3.500v4z" fill="url(#g-mid)"/>
<path d="m14 23 4.500 4-4.500 4m8 .500h9" fill="none" stroke="#b1d1fd" stroke-width="2"/>`

const volume = `
<path d="M9.500 8.500 13 5h22l3.500 3.500v28H13L9.500 40z" fill="#125a63"/>
<path d="M9.500 8.500 13 5h22l3.500 3.500L24 20z" fill="#58dccb" fill-opacity=".3"/>
<path d="M38.500 36.500V43H13l-3.500-3 3.500-3.500z" fill="#d9f7f3"/>
<path d="M16.500 14h15M16.500 19.500h9.500" stroke="#b9fff4" stroke-width="2"/>`

/** The inside of an SVG with the box 0 0 48 48. */
export function glyph(kind: Kind, extension: string, size: number): string {
  switch (kind) {
    case 'folder':
      return folder
    case 'archive':
      return box
    case 'image':
      return picture
    case 'video':
      return film
    case 'app':
      return program
    case 'book':
      return volume
    default:
      return sheet(kind, extension.length <= 4 ? extension : '', size < 40)
  }
}

const drawn = new Map<string, HTMLImageElement>()
/** The same as a picture, for drawing on a canvas; ready a moment later. */
export function glyphImage(kind: Kind, extension: string): HTMLImageElement {
  const key = `${kind} ${extension}`
  let image = drawn.get(key)
  if (!image) {
    image = new Image()
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="0 0 48 48">${defs}${glyph(kind, extension, 24)}</svg>`
    image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`
    drawn.set(key, image)
  }
  return image
}
