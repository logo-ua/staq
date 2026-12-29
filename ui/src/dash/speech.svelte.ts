/** The languages of the family, and everything that is written differently in them. */
export type Language = 'en' | 'uk' | 'ru' | 'ro' | 'he'

/** Each calls itself by its own name. */
export const languages: { value: Language; label: string }[] = [
  { value: 'en', label: 'English' },
  { value: 'uk', label: 'Українська' },
  { value: 'ru', label: 'Русский' },
  { value: 'ro', label: 'Română' },
  { value: 'he', label: 'עברית' },
]

export const locale = $state<{ code: Language }>({ code: 'en' })
export const isRtl = () => locale.code === 'he'

export function speak(code: string) {
  locale.code = languages.find((l) => l.value === code)?.value ?? 'en'
  const root = document.documentElement
  root.lang = locale.code
  root.dir = isRtl() ? 'rtl' : 'ltr'
}

/** For numbers and dates; English ones begin with the day, as everywhere here. */
export const tag = () => (locale.code === 'en' ? 'en-GB' : locale.code)

/** Keeps what is written from the left in one piece inside Hebrew: 4.1 GB, C:\Users. */
export const ltr = (s: string) => (isRtl() ? `\u2066${s}\u2069` : s)
/** Whatever it is written in, it does not mix with the words around it. */
const apart = (s: string) => (isRtl() ? `\u2068${s}\u2069` : s)

type Holes = Record<string, string | number>
const fill = (s: string, holes?: Holes) => {
  if (holes) for (const k in holes) s = s.replaceAll(`{${k}}`, () => (typeof holes[k] === 'number' ? num(holes[k]) : apart(holes[k])))
  return s
}

/** t('of', { done, size }) over the words of one program. */
export function speaker<K extends string>(words: Record<Language, Record<K, string>>) {
  return (key: K, holes?: Holes): string => fill(words[locale.code][key], holes)
}

const order: Record<Language, Intl.LDMLPluralRule[]> = {
  en: ['one', 'other'],
  uk: ['one', 'few', 'many'],
  ru: ['one', 'few', 'many'],
  ro: ['one', 'few', 'other'],
  he: ['one', 'two', 'other'],
}
/** many('files', 3): «3 файли». The forms stand in one line of the list, divided by ~ */
export function counter<K extends string>(words: Record<Language, Record<K, string>>) {
  return (key: K, n: number): string => {
    const forms = words[locale.code][key].split('~')
    const at = order[locale.code].indexOf(new Intl.PluralRules(locale.code).select(n))
    return fill(forms[at < 0 ? forms.length - 1 : Math.min(at, forms.length - 1)], { n })
  }
}

// ---------------------------------------------------------------- numbers

export function num(n: number, digits = 0, fixed = false): string {
  return new Intl.NumberFormat(tag(), { minimumFractionDigits: fixed ? digits : 0, maximumFractionDigits: digits }).format(n)
}

const nb = '\u00a0'
const latin = ['B', 'KB', 'MB', 'GB', 'TB']
const cyrillic = ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ']
export const unit = (i: number) => (locale.code === 'uk' || locale.code === 'ru' ? cyrillic : latin)[i]
export const perSecond = (i: number) => `${unit(i)}/${locale.code === 'uk' || locale.code === 'ru' ? 'с' : 's'}`
export const measured = (n: string, what: string) => ltr(`${n}${nb}${what}`)

/** 1024-based, like Explorer. */
export function bytes(n: number): string {
  let i = 0
  while (n >= 1000 && i < 4) {
    n /= 1024
    i++
  }
  return measured(num(n, i < 2 || n >= 100 ? 0 : 1), unit(i))
}

export function percent(p: number): string {
  // never show 100 % before it is really done
  return `${Math.min(p >= 1 ? 100 : 99, Math.floor(p * 100))}%`
}

const clock: Record<Language, [string, string, string]> = {
  en: ['s', 'min', 'h'],
  uk: ['с', 'хв', 'год'],
  ru: ['с', 'мин', 'ч'],
  ro: ['s', 'min', 'h'],
  he: ['שנ׳', 'דק׳', 'שע׳'],
}
/** «5 хв», «2 год 10 хв»; from ten hours on the minutes do not matter. */
export function duration(seconds: number): string {
  const [s, m, h] = clock[locale.code]
  if (seconds < 60) return `${Math.max(1, Math.ceil(seconds))}${nb}${s}`
  const minutes = Math.round(seconds / 60)
  if (minutes < 60) return `${minutes}${nb}${m}`
  const hours = Math.floor(minutes / 60)
  return minutes % 60 && hours < 10 ? `${hours}${nb}${h} ${minutes % 60}${nb}${m}` : `${hours}${nb}${h}`
}

export const when = (time: number | Date, how: Intl.DateTimeFormatOptions) =>
  new Intl.DateTimeFormat(tag(), { hour12: how.hour ? false : undefined, ...how }).format(time).replace(/\s?р\.$/, '')

/** «Назад (Alt+←)» for the hints that hang on buttons. */
export const withKeys = (text: string, keys: string) => `${text} (${ltr(keys)})`
