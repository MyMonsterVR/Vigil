import { create } from 'zustand'
import type { Bootstrap, MachineInfo, Snapshot, Totals } from '../ipc/types'
import { buildGroups, topGroups, type Group } from '../lib/groups'
import { groupKey, nextSort, type Sort, type SortKey } from '../lib/order'
import type { Resource } from '../lib/resources'
import { appendTotals, HISTORY_LENGTH } from '../lib/series'
import { findSubject, type Subject } from '../lib/subject'

export const SCREENS = ['overview', 'processes', 'performance', 'history', 'sensors', 'rules', 'startup', 'settings'] as const
export type Screen = (typeof SCREENS)[number]

export interface AppState {
  attempt: number
  epoch: number
  error: string | null
  info: MachineInfo | null
  history: Totals[]
  groups: Group[] | null
  helper: boolean
  screen: Screen
  focus: Resource
  devices: Partial<Record<Resource, string>>
  sort: Sort
  query: string
  expanded: ReadonlySet<string>
  searchCollapsed: ReadonlySet<string>
  selected: string | null
  subject: Subject | null
  closed: boolean
  reveal: boolean
  load: (bootstrap: Bootstrap) => void
  apply: (snapshot: Snapshot) => void
  fail: (error: string) => void
  retry: () => void
  go: (screen: Screen) => void
  setFocus: (focus: Resource) => void
  setDevice: (resource: Resource, id: string | undefined) => void
  sortBy: (key: SortKey) => void
  setQuery: (query: string) => void
  toggle: (groupId: string) => void
  select: (key: string) => void
  openInProcesses: (groupId: string, key: SortKey) => void
  findSlow: () => void
  revealed: () => void
}

const screenFromHash = () => SCREENS.find((s) => window.location.hash === `#/${s}`) ?? 'overview'

function inspect(groups: Group[], selected: string | null, previous: Subject | null) {
  const key = selected ?? (groups.length ? groupKey(topGroups(groups, 'cpu', 1)[0].id) : null)
  const found = key ? findSubject(key, groups) : null
  if (found) return { selected: key, subject: found, closed: false }
  return { selected: key, subject: previous, closed: previous !== null }
}

export const initialState = () => ({
  attempt: 0,
  epoch: 0,
  error: null,
  info: null,
  history: [] as Totals[],
  groups: null,
  helper: false,
  screen: screenFromHash() as Screen,
  focus: 'cpu' as Resource,
  devices: {} as Partial<Record<Resource, string>>,
  sort: { key: 'cpu', dir: -1 } as Sort,
  query: '',
  expanded: new Set<string>(),
  searchCollapsed: new Set<string>(),
  selected: null,
  subject: null,
  closed: false,
  reveal: false,
})

const toggled = (set: ReadonlySet<string>, id: string) => {
  const next = new Set(set)
  if (!next.delete(id)) next.add(id)
  return next
}

export const useStore = create<AppState>()((set) => ({
  ...initialState(),
  load: ({ info, history, snapshot }) =>
    set((s) => {
      const base = { info, error: null, epoch: s.epoch + 1 }
      let next = history.slice(-HISTORY_LENGTH)
      if (!snapshot) return { ...base, history: next }
      const last = next[next.length - 1]
      if (!last || snapshot.totals.timeMs > last.timeMs) next = appendTotals(next, snapshot.totals)
      const groups = buildGroups(snapshot.procs)
      return { ...base, helper: snapshot.helper, history: next, groups, ...inspect(groups, s.selected, s.subject) }
    }),
  apply: ({ totals, procs, helper }) =>
    set((s) => {
      const last = s.history[s.history.length - 1]
      if (last && totals.timeMs <= last.timeMs) return s
      const groups = buildGroups(procs)
      return { helper, history: appendTotals(s.history, totals), groups, ...inspect(groups, s.selected, s.subject) }
    }),
  fail: (error) => set({ error }),
  retry: () => set((s) => ({ error: null, attempt: s.attempt + 1 })),
  go: (screen) => {
    window.history.replaceState(null, '', `#/${screen}`)
    set({ screen })
  },
  setFocus: (focus) => set({ focus }),
  setDevice: (resource, id) => set((s) => ({ devices: { ...s.devices, [resource]: id } })),
  sortBy: (key) => set((s) => ({ sort: nextSort(s.sort, key) })),
  setQuery: (query) => set({ query, searchCollapsed: new Set() }),
  toggle: (id) =>
    set((s) => {
      const group = s.groups?.find((g) => g.id === id)
      if (!group || group.members.length < 2) return s
      const q = s.query.trim()
      return q
        ? { searchCollapsed: toggled(s.searchCollapsed, id), expanded: toggled(s.expanded, id) }
        : { expanded: toggled(s.expanded, id) }
    }),
  select: (selected) => set((s) => ({ ...inspect(s.groups ?? [], selected, null) })),
  openInProcesses: (id, key) => {
    window.history.replaceState(null, '', '#/processes')
    set((s) => ({
      ...inspect(s.groups ?? [], groupKey(id), null),
      screen: 'processes',
      sort: { key, dir: -1 },
      query: '',
      reveal: true,
    }))
  },
  findSlow: () => {
    const { groups, openInProcesses } = useStore.getState()
    if (groups?.length) openInProcesses(topGroups(groups, 'cpu', 1)[0].id, 'cpu')
  },
  revealed: () => set({ reveal: false }),
}))
