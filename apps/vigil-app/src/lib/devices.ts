import type { Totals } from '../ipc/types'
import { formatDisk, formatGb, formatLink, formatNet, formatPercent, formatSize, formatTemp, formatWatts } from './format'
import type { Resource } from './resources'

export interface Device {
  id: string
  label: string
  hardware: string
  value: number
  summary: string
  facts: [string, string][]
}

const known = (label: string, value: number | null, format: (v: number) => string): [string, string][] =>
  value === null ? [] : [[label, format(value)]]

export const shortGpu = (name: string) => name.replace(/\((TM|R)\)/gi, '').replace(/^(NVIDIA GeForce|NVIDIA|AMD Radeon|AMD|Intel)\s+/i, '')

export function devicesOf(resource: Resource, t: Totals): Device[] {
  switch (resource) {
    case 'gpu':
      return t.gpus.map((g) => ({
        id: g.id,
        label: shortGpu(g.name),
        hardware: g.name,
        value: g.usage,
        summary: formatPercent(g.usage),
        facts: [
          ['Memory used', formatGb(g.memUsed, g.memTotal)],
          ...known('Temperature', g.temp, formatTemp),
          ...known('Hot spot', g.hotSpot, formatTemp),
          ...known('Power', g.watts, formatWatts),
        ],
      }))
    case 'disk':
      return t.disks.map((d) => ({
        id: d.id,
        label: d.letters || `Disk ${d.id}`,
        hardware: d.name,
        value: d.read + d.write,
        summary: formatDisk(d.read + d.write),
        facts: [
          ['Read', formatDisk(d.read)],
          ['Write', formatDisk(d.write)],
          ['Active time', formatPercent(d.busy)],
          ...known('Temperature', d.temp, formatTemp),
          ['Size', formatSize(d.size)],
        ],
      }))
    case 'net':
      return t.nets.map((n) => ({
        id: n.id,
        label: n.name,
        hardware: n.hardware,
        value: n.down + n.up,
        summary: formatNet(n.down + n.up),
        facts: [
          ['Download', formatNet(n.down)],
          ['Upload', formatNet(n.up)],
          ['Link speed', formatLink(n.linkBps)],
        ],
      }))
    default:
      return []
  }
}

export function deviceSeries(resource: Resource, id: string, history: readonly Totals[]) {
  return history.map((t) => devicesOf(resource, t).find((d) => d.id === id)?.value ?? 0)
}
