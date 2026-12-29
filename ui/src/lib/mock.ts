import type { Bridge } from './bridge'
import { base, isIn, join, parent, split } from './path'
import type { About, Binned, Events, Item, Listing, Settings } from './types'

/** A computer that does not exist, for looking at the window without one. */

const H = 3_600_000
const now = Date.now()
const at = (hours: number) => now - hours * H

const english: Record<string, string> = {
  'Світанок над Говерлою': 'Dawn over Hoverla', 'Озеро Синевир': 'Lake Synevyr', 'Полонина': 'High meadow', 'Туман у долині': 'Fog in the valley',
  'Захід сонця': 'Sunset', 'Маяк': 'Lighthouse', 'Нічне небо': 'Night sky', 'Дорога додому': 'The way home', 'Оля': 'Olia', 'Карпати': 'Carpathians',
  'Квиток Київ — Львів': 'Ticket Kyiv — Lviv', 'Книги': 'Books', 'Казки': 'Tales', 'Казка про вітер': 'The tale of the wind', 'Ліс уночі': 'The wood at night',
  'Абетка': 'ABC', 'Кулінарна книга': 'Cookbook', 'Прочитай мене': 'Read me', 'Рахунок за грудень': 'Invoice, December', 'Музика для подорожі': 'Music for the road',
  'Весілля Марти': 'Marta’s wedding', 'Звіт за листопад': 'Report, November', 'Інсталяція принтера': 'Printer setup', 'Проєкт кухні': 'Kitchen design',
  'Листопадовий джаз': 'November jazz', 'Презентація курсу': 'Course slides', 'Образ диска': 'Disk image', 'Код сайту': 'Site code', 'Шрифт для листівок': 'Postcard font',
  'Збори в суботу': 'Saturday meeting', 'Чернетка': 'Draft', 'На роботу': 'For work', 'Список покупок': 'Shopping list', 'Договори': 'Contracts', 'Навчання': 'Studies',
  'Заява': 'Application', 'Бюджет 2026': 'Budget 2026', 'Листівки': 'Postcards', 'Архів фото': 'Photo archive', 'Фільми': 'Films', 'Резервна копія': 'Backup', 'Друк': 'To print',
  'Старий список': 'Old list', 'Невдалі знімки': 'Bad shots', 'Курсова робота, чернетка 3': 'Term paper, draft 3', 'Фото з відпустки': 'Holiday photos', 'Квитанція за листопад': 'Receipt, November',
  'Архів': 'Archive', 'Флешка': 'Stick', 'Багато': 'Many',
}
const native = new URLSearchParams(location.search).get('lang') === 'uk'
/** Names are Ukrainian only in a Ukrainian window. */
const say = (name: string) => {
  if (native) return name
  const at = name.lastIndexOf('.')
  const stem = english[name] ? name : name.replace(/(\.tar)?\.[^.]+$/, '')
  return at < 0 || english[name] ? (english[name] ?? name) : (english[stem] ?? stem) + name.slice(stem.length)
}

interface Node {
  item: Item
  children?: Node[]
  text?: string
  scene?: number
  archive?: boolean
}

const dir = (name: string, hours: number, children: Node[] = [], more: Partial<Item> = {}): Node => ({ item: { name: say(name), dir: true, size: null, time: at(hours), ...more }, children })
const file = (name: string, size: number, hours: number, more: Partial<Node> & { locked?: boolean; hidden?: boolean; cloud?: boolean } = {}): Node => ({
  item: { name: say(name), dir: false, size, time: at(hours), locked: more.locked, hidden: more.hidden, cloud: more.cloud },
  text: more.text,
  scene: more.scene,
})
const box = (name: string, size: number, hours: number, children: Node[]): Node => ({ item: { name: say(name), dir: false, size, time: at(hours) }, children, archive: true })
const KB = 1024
const MB = 1024 * KB
const GB = 1024 * MB

const trip = [
  file('Світанок над Говерлою.jpg', 4.8 * MB, 340, { scene: 1 }),
  file('Озеро Синевир.jpg', 5.1 * MB, 339, { scene: 2 }),
  file('Полонина.jpg', 3.9 * MB, 338, { scene: 3 }),
  file('Туман у долині.jpg', 4.2 * MB, 337, { scene: 4 }),
  file('Захід сонця.jpg', 4.4 * MB, 336, { scene: 5 }),
  file('Маяк.jpg', 3.6 * MB, 320, { scene: 6 }),
  file('Нічне небо.jpg', 6.2 * MB, 319, { scene: 7 }),
  file('Дорога додому.mp4', 184 * MB, 318, { scene: 8 }),
]

const letter = native ? `Привіт!

Збираємося в суботу о восьмій біля вокзалу. Квитки я вже купив, роздрукую
й візьму з собою. Візьміть теплий одяг: у горах уночі буває до +4.

Що ще взяти:
  - ліхтарик і запасні батарейки;
  - дощовик;
  - термос.

До зустрічі!` : `Hi!

We meet on Saturday at eight by the station. I have bought the tickets, I will print
them and bring them along. Take warm clothes: at night it is +4 up there.

Take with you as well:
  - a torch and spare batteries;
  - a raincoat;
  - a flask.

See you!`

const home = `C:\\Users\\${say('Оля')}`
const tree: Node = dir('C:\\', 1, [
  dir('Program Files', 900),
  dir('Windows', 700),
  dir('Users', 800, [
    dir('Оля', 5, [
      dir('Downloads', 1, [
        box('Карпати.zip', 236 * MB, 0.4, trip),
        file('Квиток Київ — Львів.pdf', 184 * KB, 1.2),
        box('Книги.rar', 48 * MB, 3, [
          dir('Казки', 2000, [file('Казка про вітер.epub', 2.1 * MB, 2000), file('Ліс уночі.fb2', 1.4 * MB, 2000)]),
          file('Абетка.pdf', 12 * MB, 1800),
          file('Кулінарна книга.pdf', 31 * MB, 1700),
          file('Прочитай мене.txt', 2 * KB, 1700, { text: letter }),
        ]),
        file('Рахунок за грудень.xlsx', 38 * KB, 5),
        file('Музика для подорожі.7z', 512 * MB, 26, {}),
        dir('Весілля Марти', 30, trip.slice(0, 5)),
        file('Звіт за листопад.docx', 1.3 * MB, 31),
        file('Інсталяція принтера.exe', 74 * MB, 52),
        file('Проєкт кухні.dwg', 9.4 * MB, 75),
        file('Захід сонця.jpg', 4.4 * MB, 98, { scene: 5 }),
        file('Листопадовий джаз.mp3', 9.8 * MB, 121),
        file('Презентація курсу.pptx', 22 * MB, 170),
        file('Образ диска.iso', 4.6 * GB, 240),
        file('Код сайту.tar.gz', 6.1 * MB, 290),
        file('Шрифт для листівок.otf', 212 * KB, 400),
        file('Збори в суботу.txt', 1 * KB, 410, { text: letter }),
        file('Чернетка.html', 14 * KB, 600),
        file('desktop.ini', 1 * KB, 800, { hidden: true }),
      ]),
      dir('Desktop', 2, [file('STAQ.lnk', 2 * KB, 3), dir('На роботу', 9), file('Список покупок.txt', 1 * KB, 20, { text: native ? 'Хліб\nМолоко\nКава\nЯблука' : 'Bread\nMilk\nCoffee\nApples' })]),
      dir('Documents', 12, [dir('Договори', 60), dir('Навчання', 300), file('Заява.docx', 42 * KB, 90), file('Бюджет 2026.xlsx', 88 * KB, 40)]),
      dir('Pictures', 90, [dir('Карпати', 319, trip), dir('Листівки', 1300), ...trip]),
      dir('Music', 500, [file('Листопадовий джаз.mp3', 9.8 * MB, 121)]),
      dir('Videos', 700, [file('Дорога додому.mp4', 184 * MB, 318, { scene: 8 })]),
    ]),
  ]),
])
const other = dir('D:\\', 400, [dir('Архів фото', 5000, trip), dir('Фільми', 900), box('Резервна копія.7z', 18 * GB, 160, [dir('Documents', 160), dir('Pictures', 160)])])
const stick = dir('E:\\', 40, [file('Друк.pdf', 2.2 * MB, 40)])

const scenes = [
  ['#dfe9ee', '#f4efe6', '#9db4a4', '#6d8b7c', '#f2c14e'],
  ['#f7c59f', '#fdeccf', '#a78a9c', '#5f5a78', '#ffe08a'],
  ['#a8c8d8', '#dcebf0', '#5d8f8a', '#2f6370', '#ffffff'],
  ['#c3dbe6', '#eef4e8', '#93b56b', '#5f8a45', '#ffd97a'],
  ['#d8dde2', '#eceff1', '#a7b3ba', '#75848e', '#ffffff'],
  ['#f28f5b', '#fbd08a', '#8a4f6b', '#43325a', '#fff0b8'],
  ['#b7d3dc', '#f6ead6', '#4f8a99', '#2c5b70', '#ffffff'],
  ['#1f2b4a', '#4a4f7d', '#262a45', '#151a30', '#fdf6d8'],
  ['#e9c9a0', '#f7ead2', '#a08e6a', '#6a6450', '#fff4c9'],
]
/** A small landscape instead of a photograph. */
function scene(n: number): string {
  const [sky, low, far, near, sun] = scenes[n % scenes.length]
  const stars = n === 7 ? [...Array(40)].map((_, i) => `<circle cx="${(i * 97) % 300}" cy="${(i * 53) % 110}" r="${0.5 + (i % 3) * 0.4}" fill="#fff" opacity=".8"/>`).join('') : ''
  const house = n === 6 ? '<path d="M214 78h16l5 62h-26z" fill="#f7f3ea"/><path d="M212 92h20l1 13h-22zM210 120h24l1 13h-26z" fill="#d9563f"/><path d="M215 66h14v12h-14z" fill="#43505c"/><path d="M213 66l9-9 9 9z" fill="#d9563f"/>' : ''
  const water = n === 2 || n === 6 ? `<rect y="140" width="300" height="60" fill="${near}"/><path d="M0 150q20-6 40 0t40 0 40 0 40 0 40 0 40 0 40 0 40 0" stroke="#fff" stroke-opacity=".35" stroke-width="2.500" fill="none"/><path d="M20 168q15-5 30 0t30 0 30 0 30 0 30 0 30 0 30 0" stroke="#fff" stroke-opacity=".22" stroke-width="2.500" fill="none"/>` : ''
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200" width="1500" height="1000"><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop stop-color="${sky}"/><stop offset="1" stop-color="${low}"/></linearGradient><rect width="300" height="200" fill="url(#s)"/>${stars}<circle cx="${70 + n * 21}" cy="${62 + (n % 3) * 14}" r="${n === 7 ? 9 : 15}" fill="${sun}"/><path d="M0 138 42 96l28 24 46-52 40 44 34-30 52 46 58-34v106H0z" fill="${far}"/>${water || `<path d="M0 164q42-30 88-14t92-10 120 16v44H0z" fill="${near}"/>`}${house}</svg>`
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`
}

function find(path: string): Node | null {
  const drive = path.slice(0, 3).toUpperCase()
  let at: Node | null = drive === 'C:\\' ? tree : drive === 'D:\\' ? other : drive === 'E:\\' ? stick : null
  for (const part of path.slice(3).split('\\').filter(Boolean)) at = at?.children?.find((c) => c.item.name.toLowerCase() === part.toLowerCase()) ?? null
  return at
}
function outer(path: string): string | null {
  let found: string | null = null
  for (let p: string | null = path; p; p = parent(p)) if (find(p)?.archive) found = p
  return found
}
const count = (n: Node): [number, number] => (n.children && n.item.dir) || n.archive ? (n.children ?? []).map(count).reduce((a, b) => [a[0] + b[0], a[1] + b[1]], [0, 0]) : [n.item.size ?? 0, 1]
const refused = async (kind: string): Promise<never> => {
  const { Trouble } = await import('./bridge')
  throw new Trouble({ kind, text: '' })
}

export function mock(): Bridge {
  const query = new URLSearchParams(location.search)
  const heard = new Map<string, ((about: never) => void)[]>()
  const emit = <K extends keyof Events>(event: K, about: Events[K]) => heard.get(event)?.forEach((then) => then(about as never))
  ;(window as unknown as Record<string, unknown>).emit = emit
  let bin: Binned[] = [
    { id: '1', name: say('Старий список.txt'), from: `${home}\\Desktop`, dir: false, size: 2 * KB, gone: at(3) },
    { id: '2', name: say('Невдалі знімки'), from: `${home}\\Pictures`, dir: true, size: 640 * MB, gone: at(28) },
    { id: '3', name: 'setup_old.exe', from: `${home}\\Downloads`, dir: false, size: 112 * MB, gone: at(75) },
  ]
  let jobs = 100
  let clip: { paths: string[]; cut: boolean } | null = null
  const settings: Settings = {
    language: (query.get('lang') as Settings['language']) ?? 'en',
    look: { view: 'list', sort: 'name', descending: false },
    looks: {},
    hidden: false,
    last: query.has('last'),
    folder: query.get('last'),
    pinned: [],
    unlisted: [],
    order: [],
    sweep: true,
    pack: { kind: 'zip', level: 'normal' },
    greeted: true,
  }
  const slow = Number(query.get('slow') ?? 0)
  let stuck = Number(query.get('stuck') ?? 0)
  // a folder to try patience with
  const many = Number(query.get('many') ?? 0)
  if (many) find(home)!.children!.push(dir('Багато', 1, [...Array(many)].map((_, i) => file(`файл ${i}.txt`, i, i / 100))))

  /** Work that takes as long as it is told to. */
  function work(kind: Events['finished']['kind'], act: () => string[], bytes = 0, files = 1, undo = true): Promise<number> {
    const id = ++jobs
    const start = performance.now()
    const long = slow || Math.min(2600, bytes / (300 * KB))
    const step = () => {
      const part = Math.min(1, (performance.now() - start) / Math.max(1, long))
      if (part < 1) {
        emit('jobs', [{ id, kind, done: bytes * part, total: bytes, files: Math.floor(files * part), of: files, now: trip[Math.floor(part * 7)].item.name, asking: false }])
        return void setTimeout(step, 100)
      }
      emit('finished', { id, kind, report: { made: act(), failed: [], hurt: [], skipped: 0, files }, error: null, undo })
    }
    setTimeout(step, 30)
    return Promise.resolve(id)
  }
  const insert = (folder: string, node: Node): string => {
    const to = find(folder)!
    let name = node.item.name
    const [stem, end] = split(name, node.item.dir)
    for (let i = 2; to.children!.some((c) => c.item.name === name); i++) name = `${stem} (${i})${end}`
    to.children!.push({ ...node, item: { ...node.item, name } })
    return join(folder, name)
  }
  const old = ([
    ['Інсталяція принтера.exe', 74 * MB, 61], ['Образ диска.iso', 4.6 * GB, 48], ['Курсова робота, чернетка 3.docx', 1.3 * MB, 47], ['Фото з відпустки', 812 * MB, 40],
    ['Квитанція за листопад.pdf', 184 * KB, 38], ['Музика для подорожі.7z', 512 * MB, 36], ['Шрифт для листівок.otf', 212 * KB, 33],
  ] as const).map(([name, size, days]) => ({ name: say(name), size, dir: !name.includes('.'), since: Date.now() / 1000 - days * 86400 }))
  const drop = (path: string) => {
    const from = find(parent(path)!)!
    from.children = from.children!.filter((c) => c.item.name !== base(path))
  }
  const sum = (paths: string[]) => paths.map((p) => count(find(p)!)).reduce((a, b) => [a[0] + b[0], a[1] + b[1]], [0, 0])

  const bridge: Bridge = {
    boot: async () => ({
      version: __VERSION__,
      settings,
      known: (['downloads', 'desktop', 'documents', 'pictures', 'music', 'videos'] as const).map((kind) => ({ kind, path: `${home}\\${kind[0].toUpperCase()}${kind.slice(1)}` })),
      drives: [
        { path: 'C:\\', label: '', kind: 'fixed', free: 142 * GB, total: 476 * GB },
        { path: 'D:\\', label: say('Архів'), kind: 'fixed', free: 61 * GB, total: 931 * GB },
        { path: 'E:\\', label: say('Флешка'), kind: 'removable', free: 11.2 * GB, total: 14.4 * GB },
      ],
      orders: query.has('open') ? [{ path: query.get('open')!, unpack: false }] : [],
      archives: ['zip', 'docx', 'exe', 'jar'],
      engine: true,
    }),
    painted: () => {
      document.body.setAttribute('data-ready', '')
      emit('bin', [bin.length, 752 * MB])
      if (query.has('old')) setTimeout(() => emit('old', old), 400)
    },
    saveSettings: async () => {},
    on: (event, then) => void heard.set(event, [...(heard.get(event) ?? []), then as (about: never) => void]),
    list: async (path): Promise<Listing> => {
      // like a folder on a computer that is off: ?last=<folder>&stuck=<how many of the first questions>
      if (stuck > 0 && stuck--) await new Promise(() => {})
      const node = find(path)
      if (!node) return refused('missing')
      if (!node.children) return refused('notarchive')
      const file = outer(path)
      const [size, files] = file ? count(find(file)!) : [0, 0]
      const archive: About | null = file ? { file, format: 'zip', can_change: !file.endsWith('.iso'), hurt: false, comment: null, files, size } : null
      return { path, items: node.children.map((c) => c.item), archive }
    },
    item: async (path) => find(path)?.item ?? refused('missing'),
    measure: async (paths) => sum(paths),
    search: async (root, text, _, id) => {
      const words = text.toLowerCase().split(/\s+/).filter(Boolean)
      const all: Item[] = []
      const walk = (path: string, n: Node) => {
        for (const c of n.children ?? []) {
          if (words.every((w) => c.item.name.toLowerCase().includes(w.replace(/\*/g, '')))) all.push({ ...c.item, folder: path })
          if (c.item.dir) walk(join(path, c.item.name), c)
        }
      }
      walk(root, find(root)!)
      emit('found', { id, items: all })
    },
    stop: () => {},
    watch: () => {},
    lookText: async (path) => {
      const text = find(path)?.text
      return text ? { text, more: false } : null
    },
    kind: async () => null,
    url: (path) => (find(path)?.scene !== undefined ? scene(find(path)!.scene!) : query.get('pdf') && path.endsWith('.pdf') ? query.get('pdf')! : 'about:blank'),
    thumb: (path) => (find(path)?.scene !== undefined ? scene(find(path)!.scene!) : ''),
    open: async () => {},
    follow: async () => null,
    properties: () => {},
    systemMenu: () => {},
    eject: async () => {},
    bring: (paths, to, moving) => {
      const [bytes, files] = sum(paths)
      return work(moving ? 'move' : 'copy', () => paths.map((p) => {
        const node = find(p)!
        if (moving) drop(p)
        return insert(to, node)
      }), bytes, files)
    },
    erase: (paths) => work('erase', () => (paths.forEach(drop), []), 0, paths.length, false),
    recycle: (paths) => work('recycle', () => {
      for (const p of paths) {
        const { item } = find(p)!
        bin = [{ id: String(++jobs), name: item.name, from: parent(p)!, dir: item.dir, size: item.size, gone: Date.now() }, ...bin]
        drop(p)
      }
      emit('bin', [bin.length, 752 * MB])
      return []
    }, 0, paths.length),
    unpack: (paths, to) => {
      const [bytes, files] = sum(paths)
      return work('unpack', () => paths.map((p) => insert(to ?? parent(outer(p) ?? p)!, dir(split(base(p), false)[0], 0, find(p)?.children ?? []))), bytes, files)
    },
    pack: (paths, folder, name, options) => work('pack', () => [insert(folder, box(`${name}.${options.kind}`, sum(paths)[0] * 0.8, 0, paths.map((p) => find(p)!)))], sum(paths)[0], sum(paths)[1]),
    test: () => work('test', () => [], 200 * MB, 12, false),
    rename: (path, name) => work('rename', () => ((find(path)!.item = { ...find(path)!.item, name }), [join(parent(path)!, name)])),
    folder: (up, name) => work('folder', () => [insert(up, dir(name, 0))]),
    putBack: () => work('update', () => [], 0, 1, false),
    paste: (to) => (clip ? (clip.paths.length ? bridge.bring(clip.paths, to, clip.cut) : Promise.resolve(0)) : Promise.resolve(0)),
    undo: () => Promise.resolve({ job: 0, erase: query.has('stick') ? ['E:\\Карпати'] : [] }),
    sweepAgree: (now) => void (now && work('sweep', () => [], 0, old.length)),
    sweepBack: () => work('undo', () => []),
    cancel: () => {},
    answer: () => {},
    hasBin: async (paths) => paths.every((p) => !isIn(p, 'E:\\')),
    copy: async (paths, cut) => void (clip = { paths, cut }),
    canPaste: async () => !!clip,
    copyPath: async () => {},
    landing: () => {},
    drag: () => {},
    bin: async () => bin,
    binRestore: async (ids) => void (bin = bin.filter((b) => !ids.includes(b.id))),
    binPurge: async (ids) => void (bin = bin.filter((b) => !ids.includes(b.id))),
    binEmpty: async () => void ((bin = []), emit('bin', [0, 0])),
    pickFolder: async () => `${home}\\Documents`,
    defaultApps: async () => {},
    licenses: async () => {},
    visit: async () => {},
    quit: (now) => (now ? void 0 : emit('closing', null)),
    pong: () => {},
    note: (text) => console.error(text),
    minimize: () => {},
    toggleMaximize: () => {},
    close: () => emit('collapsed', null),
    grab: () => {},
    onWindow: () => {},
  }
  return bridge
}
