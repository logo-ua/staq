/** Paths go through archives as through folders: C:\x\a.zip\docs. */
export const sep = __DEMO__ || navigator.userAgent.includes('Windows') ? '\\' : '/'

/** The bin is a place too, though it has no path. */
export const BIN = 'bin:'

export function join(folder: string, name: string): string {
  return folder.endsWith(sep) ? folder + name : folder + sep + name
}

/** `C:\`, `\\server\share` or `/`: there is nothing above them. */
function root(path: string): string {
  if (sep === '/') return '/'
  const share = /^\\\\[^\\]+\\[^\\]+\\?/.exec(path)
  return share ? share[0] : path.slice(0, 3)
}

export function parent(path: string): string | null {
  if (path === BIN || path.length <= root(path).length) return null
  const at = path.replace(/[\\/]+$/, '').lastIndexOf(sep)
  return at < root(path).length ? root(path) : path.slice(0, at)
}

export function base(path: string): string {
  if (path.length <= root(path).length) return path
  return path.slice(path.lastIndexOf(sep) + 1)
}

/** The path itself and everything above it, from the top. */
export function above(path: string): string[] {
  const all: string[] = []
  for (let at: string | null = path; at !== null; at = parent(at)) all.unshift(at)
  return all
}

export function isIn(path: string, folder: string): boolean {
  const a = path.toLowerCase()
  const b = folder.toLowerCase()
  return a === b || a.startsWith(b.endsWith(sep) ? b : b + sep)
}

export const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase()

/** The name and its ending; `tar.gz` is one ending. */
export function split(name: string, dir: boolean): [string, string] {
  if (dir) return [name, '']
  const m = /^(.+?)((?:\.tar)?\.[^.\s]+)$/i.exec(name)
  if (!m) return [name, '']
  const tar = /^(.+)(\.tar\.[^.\s]+)$/i.exec(name)
  if (tar) return [tar[1], tar[2]]
  const at = name.lastIndexOf('.')
  return [name.slice(0, at), name.slice(at)]
}

export function ext(name: string): string {
  const at = name.lastIndexOf('.')
  return at > 0 ? name.slice(at + 1).toLowerCase() : ''
}
