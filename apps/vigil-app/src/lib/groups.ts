import type { ProcKind, ProcSample } from '../ipc/types'
import type { Resource } from './resources'

export interface Group {
  id: string
  root: ProcSample
  members: ProcSample[]
  name: string
  kind: ProcKind
  cpu: number
  gpu: number
  mem: number
  disk: number
  net: number | null
  threads: number
  hung: boolean
  suspended: boolean
  hasWindow: boolean
}

export function buildGroups(procs: readonly ProcSample[]): Group[] {
  const byGroup = new Map<string, ProcSample[]>()
  for (const p of procs) {
    const list = byGroup.get(p.group)
    if (list) list.push(p)
    else byGroup.set(p.group, [p])
  }
  return Array.from(byGroup, ([id, members]) => {
    const root = members.find((p) => p.id === id) ?? members[0]
    let cpu = 0
    let gpu = 0
    let mem = 0
    let disk = 0
    let threads = 0
    let net: number | null = null
    let hung = false
    let suspended = true
    let hasWindow = false
    for (const p of members) {
      cpu += p.cpu
      gpu += p.gpu
      mem += p.mem
      disk += p.disk
      threads += p.threads
      if (p.net !== null) net = (net ?? 0) + p.net
      hung ||= p.hung
      suspended &&= p.suspended
      hasWindow ||= p.hasWindow
    }
    return {
      id,
      root,
      members,
      name: root.name,
      kind: root.kind,
      cpu,
      gpu: Math.min(100, gpu),
      mem,
      disk,
      net,
      threads,
      hung,
      suspended,
      hasWindow,
    }
  })
}

export function statusText(item: { hung: boolean; suspended: boolean; kind: ProcKind }, count = 1) {
  if (item.hung) return 'Not responding'
  if (item.suspended) return 'Suspended'
  if (item.kind === 'critical') return 'Critical'
  if (item.kind === 'protected') return 'Protected'
  return count > 1 ? `${count} processes` : ''
}

export function topGroups(groups: readonly Group[], key: Resource, n: number) {
  return [...groups].sort((a, b) => (b[key] ?? 0) - (a[key] ?? 0) || a.name.localeCompare(b.name)).slice(0, n)
}
