import type { DiskUse, EngineUse, GpuUse, MachineInfo, NetUse, Totals } from '../ipc/types'
import {
  formatCache,
  formatCount,
  formatCpu,
  formatGb,
  formatGhz,
  formatLink,
  formatMem,
  formatMs,
  formatNet,
  formatSize,
  formatTemp,
  formatUptime,
  formatWatts,
} from './format'
import type { Resource } from './resources'

export type Fact = [label: string, value: string]

export interface Details {
  live: Fact[]
  specs: Fact[]
}

const known = <T>(label: string, value: T | null | undefined, format: (v: T) => string = String): Fact[] =>
  value === null || value === undefined ? [] : [[label, format(value)]]

const yesNo = (v: boolean) => (v ? 'Yes' : 'No')

export function cpuDetails(t: Totals, info: MachineInfo): Details {
  const { cores, sockets } = info.hardware
  return {
    live: [
      ['Usage', formatCpu(t.cpu)],
      ['Speed', formatGhz(t.cpuMhz)],
      ...known('Temperature', t.cpuTemp, formatTemp),
      ...known('Power', t.cpuWatts, formatWatts),
      ['Processes', formatCount(t.processes)],
      ['Threads', formatCount(t.threads)],
      ['Handles', formatCount(t.handles)],
      ['Up time', formatUptime(t.uptimeS)],
    ],
    specs: [
      ['Base speed', formatGhz(info.baseMhz)],
      ...(sockets ? known('Sockets', sockets) : []),
      ...known('Cores', cores),
      ['Logical processors', String(info.logicalCpus)],
      ['Virtualization', info.virtualization ? 'On' : 'Off'],
      ...info.caches.flatMap((size, i): Fact[] => (size ? [[`L${i + 1} cache`, formatCache(size)]] : [])),
    ],
  }
}

export function memoryDetails(t: Totals, info: MachineInfo): Details {
  const { memKind, memSpeed, memSticks, memSlots, memForm } = info.hardware
  const reserved = info.memInstalled - info.memTotal
  return {
    live: [
      ['In use', formatMem(t.memUsed)],
      ['Available', formatMem(t.memAvailable)],
      ['Compressed', formatMem(t.memCompressed)],
      ['Cached', formatMem(t.memCached)],
      ['Paged pool', formatMem(t.memPagedPool)],
      ['Non-paged pool', formatMem(t.memNonPagedPool)],
    ],
    specs: [
      ...known('Speed', memSpeed, (v) => `${v} MT/s`),
      ...known('Type', memKind),
      ...(memSlots ? [['Slots used', `${memSticks} of ${memSlots}`] as Fact] : []),
      ...known('Form factor', memForm),
      ...(reserved > 0 ? [['Reserved by hardware', formatMem(reserved)] as Fact] : []),
    ],
  }
}

export interface Slice {
  name: string
  about: string
  bytes: number
}

export function memorySlices(t: Totals): Slice[] {
  if (t.memModified === null || t.memFree === null) return []
  return [
    { name: 'Apps and Windows', about: 'Memory being used right now', bytes: Math.max(0, t.memUsed - t.memModified) },
    { name: 'Modified', about: 'Has to be saved to disk before it can be reused', bytes: t.memModified },
    { name: 'Standby', about: 'Recently used files, handed over the moment an app needs room', bytes: Math.max(0, t.memAvailable - t.memFree) },
    { name: 'Free', about: 'Not used for anything', bytes: t.memFree },
  ]
}

const gpuDetails = (g: GpuUse): Details => ({
  live: [
    ['Dedicated memory', formatGb(g.memUsed, g.memTotal)],
    ['Shared memory', formatGb(g.sharedUsed, g.sharedTotal)],
    ['Total memory', formatGb(g.memUsed + g.sharedUsed, g.memTotal + g.sharedTotal)],
    ...known('Temperature', g.temp, formatTemp),
    ...known('Hot spot', g.hotSpot, formatTemp),
    ...known('Memory temperature', g.memTemp, formatTemp),
    ...known('Power', g.watts, formatWatts),
    ...known('Fan', g.fanRpm, (v) => `${v} rpm`),
  ],
  specs: [
    ...known('Driver version', g.driverVersion),
    ...known('Driver date', g.driverDate),
    ...known('DirectX version', g.directx),
    ...known('Location', g.location),
    ...(g.memReserved ? [['Reserved by hardware', formatMem(g.memReserved)] as Fact] : []),
  ],
})

const diskDetails = (d: DiskUse): Details => ({
  live: [['Average response', formatMs(d.responseMs)], ...known('Temperature', d.temp, formatTemp), ...(d.formatted ? [['Free space', formatSize(d.free)] as Fact] : [])],
  specs: [
    ['Capacity', formatSize(d.size)],
    ...(d.formatted ? [['Formatted', formatSize(d.formatted)] as Fact] : []),
    ...known('Type', d.kind),
    ['System disk', yesNo(d.system)],
    ['Page file', yesNo(d.pageFile)],
  ],
})

const netDetails = (n: NetUse): Details => ({
  live: [
    ['Download', formatNet(n.down)],
    ['Upload', formatNet(n.up)],
    ['Link speed', formatLink(n.linkBps)],
    ...known('Signal', n.wifiBars, (v) => `${v} of 5 bars`),
  ],
  specs: [
    ['Adapter', n.name],
    ...known('Connection type', n.kind),
    ...known('Wi-Fi network', n.wifiName),
    ...known('DNS name', n.dnsName),
    ...n.ipv4.map((ip): Fact => ['IPv4 address', ip]),
    ...n.ipv6.map((ip): Fact => ['IPv6 address', ip]),
  ],
})

export function deviceDetails(resource: Resource, id: string, t: Totals): Details {
  const find = <T extends { id: string }>(list: T[], details: (one: T) => Details) => {
    const one = list.find((x) => x.id === id)
    return one ? details(one) : { live: [], specs: [] }
  }
  if (resource === 'gpu') return find(t.gpus, gpuDetails)
  if (resource === 'disk') return find(t.disks, diskDetails)
  return find(t.nets, netDetails)
}

const MAIN_ENGINES = ['3D', 'Copy', 'Video encode', 'Video decode', 'Video encode and decode', 'Compute']

export function enginesOf(id: string, history: readonly Totals[]): { name: string; values: number[] }[] {
  const past = history.map((t) => new Map((t.gpus.find((g) => g.id === id)?.engines ?? []).map((e: EngineUse) => [e.name, e.usage])))
  const rank = (name: string) => (MAIN_ENGINES.indexOf(name) + 1 || MAIN_ENGINES.length + 1)
  return [...new Set(past.flatMap((engines) => [...engines.keys()]))]
    .map((name) => ({ name, values: past.map((engines) => engines.get(name) ?? 0) }))
    .filter(({ name, values }) => MAIN_ENGINES.includes(name) || values.some((v) => v >= 0.5))
    .sort((a, b) => rank(a.name) - rank(b.name) || a.name.localeCompare(b.name))
}

