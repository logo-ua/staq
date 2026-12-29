import { ltr } from '../dash/speech.svelte'
import { T } from './i18n.svelte'
import { ext } from './path'
import type { Item } from './types'

export type Kind =
  | 'folder' | 'archive' | 'image' | 'video' | 'audio' | 'pdf' | 'doc' | 'sheet' | 'slides'
  | 'text' | 'code' | 'app' | 'font' | 'book' | 'other'

const table: Record<Exclude<Kind, 'folder' | 'other'>, string> = {
  archive:
    'zip rar 7z tar gz tgz bz2 tbz tbz2 xz txz zst tzst lz4 tlz4 lz tlz lzma br tbr lzo tzo z taz cab arj lzh lha ace arc ark zoo ha uc2 sqz hyp lzx sit ' +
    'cpio rpm deb iso img bin mdf dmg wim swm esd squashfs vhd vhdx vmdk vdi qcow2 xar pkg zipx apk ipa 001 ar',
  image: 'jpg jpeg jpe jfif png gif webp avif bmp dib ico cur svg heic heif tif tiff psd raw cr2 cr3 nef arw dng raf orf rw2',
  video: 'mp4 m4v mov mkv webm avi wmv mpg mpeg m2ts ts 3gp flv ogv vob',
  audio: 'mp3 m4a aac flac wav ogg oga opus wma aif aiff mid midi amr ape',
  pdf: 'pdf',
  doc: 'doc docx docm dot dotx rtf odt pages wps',
  sheet: 'xls xlsx xlsm xlsb ods numbers csv tsv',
  slides: 'ppt pptx pptm pps ppsx odp key',
  text: 'txt md markdown log nfo readme srt sub vtt ass ini cfg conf properties env',
  code:
    'js mjs cjs ts tsx jsx json json5 html htm css scss less xml yaml yml toml py rb php java kt kts c h cpp cc hpp cs go rs swift m sh bash bat cmd ps1 psm1 ' +
    'sql lua pl r vue svelte gradle cmake dockerfile gitignore diff patch tex vbs reg inf plist lock map ipynb',
  app: 'exe msi msix appx com scr lnk url jar appref-ms',
  font: 'ttf otf woff woff2 ttc fon',
  book: 'epub fb2 mobi azw3 djvu djv chm',
}

const byExt = new Map(Object.entries(table).flatMap(([kind, all]) => all.split(' ').map((e) => [e, kind as Kind])))

export function kindOf(item: Pick<Item, 'name' | 'dir'>): Kind {
  if (item.dir) return 'folder'
  const e = ext(item.name)
  // the second and further files of an archive in parts
  if (/^(r\d\d|z\d\d|\d{3})$/.test(e)) return 'archive'
  return byExt.get(e) ?? 'other'
}

/** Set at the start: endings of everything that can be opened as an archive. */
let openable = new Set<string>()
export const setOpenable = (all: string[]) => (openable = new Set(all))

/** Can be looked into, although a double click does something else with it. */
export function hasInside(item: Pick<Item, 'name' | 'dir'>): boolean {
  return !item.dir && (kindOf(item) === 'archive' || openable.has(ext(item.name)))
}

/** Pictures the page can show itself, without a program that knows how. */
const web = new Set('jpg jpeg jpe jfif png gif webp avif bmp dib ico cur svg'.split(' '))
export const isWebImage = (name: string) => web.has(ext(name))

/** Has a face of its own that is better than any sign. */
export function hasPicture(item: Item): boolean {
  const kind = kindOf(item)
  return kind === 'image' || kind === 'video'
}
export const hasIcon = (item: Item) => ['exe', 'lnk', 'ico', 'msi', 'url'].includes(ext(item.name))

/** «Зображення JPG», «JPG image» */
export function describe(item: Pick<Item, 'name' | 'dir'>): string {
  const kind = kindOf(item)
  const e = ext(item.name)
  if (e === 'lnk') return T('k_link')
  const plain = T(`k_${kind}`)
  // what these are says enough by itself
  return kind === 'folder' || kind === 'pdf' || !e || e.length > 5 ? plain : T('kind_ext', { ext: ltr(e.toUpperCase()), kind: plain })
}
