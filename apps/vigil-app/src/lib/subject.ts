import type { ProcKind, ProcSample } from '../ipc/types'
import type { Group } from './groups'
import { groupKey, procKey } from './order'

export interface Subject {
  key: string
  id: string
  name: string
  exe: string
  kind: ProcKind
  service: boolean
  suspended: boolean
  hung: boolean
  user: string | null
  pid: number
  company: string | null
  threads: number
  startedMs: number
  path: string | null
  cpu: number
  mem: number
  members: string[]
}

function toSubject(key: string, p: ProcSample, rest: Pick<Subject, 'hung' | 'suspended' | 'threads' | 'cpu' | 'mem' | 'members'>): Subject {
  return {
    key,
    id: p.id,
    name: p.name,
    exe: p.exe,
    kind: p.kind,
    service: p.service,
    user: p.user,
    pid: p.pid,
    company: p.company,
    startedMs: p.startedMs,
    path: p.path,
    ...rest,
  }
}

export function findSubject(key: string, groups: readonly Group[]): Subject | null {
  const id = key.slice(2)
  if (key === groupKey(id)) {
    const g = groups.find((x) => x.id === id)
    if (!g) return null
    return toSubject(key, g.root, {
      hung: g.hung,
      suspended: g.suspended,
      threads: g.threads,
      cpu: g.cpu,
      mem: g.mem,
      members: [g.root, ...g.members.filter((p) => p !== g.root)].map((p) => p.id),
    })
  }
  for (const g of groups) {
    const p = g.members.find((x) => x.id === id)
    if (p) return toSubject(procKey(id), p, { hung: p.hung, suspended: p.suspended, threads: p.threads, cpu: p.cpu, mem: p.mem, members: [p.id] })
  }
  return null
}
