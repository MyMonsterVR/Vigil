import type { ProcSample } from '../ipc/types'
import { statusText, type Group } from './groups'
import { SECTIONS, sectionOf, type Section } from './sections'

export type SortKey = 'name' | 'status' | 'cpu' | 'gpu' | 'mem' | 'disk' | 'net'

export interface Sort {
  key: SortKey
  dir: 1 | -1
}

export function nextSort(current: Sort, key: SortKey): Sort {
  if (current.key === key) return { key, dir: current.dir === 1 ? -1 : 1 }
  return { key, dir: key === 'name' || key === 'status' ? 1 : -1 }
}

interface Sortable {
  id: string
  name: string
  hung: boolean
  cpu: number
  gpu: number
  mem: number
  disk: number
  net: number | null
  suspended: boolean
  kind: ProcSample['kind']
  members?: ProcSample[]
}

function statusRank(item: Sortable) {
  const count = item.members?.length ?? 1
  const text = statusText(item, count)
  if (item.hung) return 0
  if (item.suspended) return 1
  if (item.kind === 'critical') return 2
  if (item.kind === 'protected') return 3
  return text ? 4 + 1 / count : 10
}

export function comparator({ key, dir }: Sort) {
  return (a: Sortable, b: Sortable) => {
    if (a.hung !== b.hung) return a.hung ? -1 : 1
    let diff = 0
    if (key === 'name') diff = a.name.localeCompare(b.name)
    else if (key === 'status') diff = statusRank(a) - statusRank(b)
    else diff = (a[key] ?? 0) - (b[key] ?? 0)
    return diff * dir || a.name.localeCompare(b.name) || a.id.localeCompare(b.id)
  }
}

export function ordered<T>(
  items: readonly T[],
  compare: (a: T, b: T) => number,
  keyOf: (item: T) => string,
  held: ReadonlyMap<string, number> | null,
) {
  const sorted = [...items].sort(compare)
  if (!held) return sorted
  return sorted.sort((a, b) => (held.get(keyOf(a)) ?? Infinity) - (held.get(keyOf(b)) ?? Infinity) || 0)
}

export const groupKey = (id: string) => `g:${id}`
export const procKey = (id: string) => `p:${id}`

export type Row =
  | { key: string; type: 'section'; section: Section; count: number }
  | { key: string; type: 'group'; group: Group; expanded: boolean }
  | { key: string; type: 'proc'; proc: ProcSample }

const matches = (p: ProcSample, q: string) =>
  p.name.toLowerCase().includes(q) ||
  p.exe.toLowerCase().includes(q) ||
  String(p.pid).includes(q) ||
  (p.company?.toLowerCase().includes(q) ?? false)

export interface RowOptions {
  sort: Sort
  query: string
  expanded: ReadonlySet<string>
  searchCollapsed: ReadonlySet<string>
  held: ReadonlyMap<string, number> | null
}

export function buildRows(groups: readonly Group[], { sort, query, expanded, searchCollapsed, held }: RowOptions) {
  const q = query.trim().toLowerCase()
  const compare = comparator(sort)
  const found: { group: Group; children: ProcSample[]; open: boolean }[] = []

  for (const group of groups) {
    const multi = group.members.length > 1
    let children = group.members
    let open = multi && expanded.has(group.id)
    if (q && !matches(group.root, q)) {
      children = group.members.filter((p) => matches(p, q))
      if (!children.length) continue
      open = multi && !searchCollapsed.has(group.id)
    }
    found.push({ group, children, open })
  }

  const rows: Row[] = []
  const top = ordered(
    found,
    (a, b) => compare(a.group, b.group),
    (f) => groupKey(f.group.id),
    held,
  )
  for (const section of SECTIONS) {
    const inside = top.filter((f) => sectionOf(f.group) === section)
    if (!inside.length) continue
    rows.push({ key: `s:${section}`, type: 'section', section, count: inside.length })
    for (const { group, children, open } of inside) {
      rows.push({ key: groupKey(group.id), type: 'group', group, expanded: open })
      if (!open) continue
      for (const proc of ordered(children, compare, (p) => procKey(p.id), held)) {
        rows.push({ key: procKey(proc.id), type: 'proc', proc })
      }
    }
  }
  return rows
}
