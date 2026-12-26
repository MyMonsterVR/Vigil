import type { Metric, Rule, Totals } from '../ipc/types'
import { shortGpu } from './devices'

export const METRICS: Record<Metric, { name: string; unit: '%' | ' °C'; start: number; max: number; per?: 'gpu' | 'disk' }> = {
  cpu: { name: 'CPU usage', unit: '%', start: 90, max: 100 },
  cpuTemp: { name: 'CPU temperature', unit: ' °C', start: 85, max: 110 },
  memory: { name: 'Memory use', unit: '%', start: 90, max: 100 },
  gpu: { name: 'GPU usage', unit: '%', start: 95, max: 100, per: 'gpu' },
  gpuTemp: { name: 'GPU temperature', unit: ' °C', start: 80, max: 110, per: 'gpu' },
  diskBusy: { name: 'Disk active time', unit: '%', start: 95, max: 100, per: 'disk' },
  diskTemp: { name: 'Disk temperature', unit: ' °C', start: 65, max: 90, per: 'disk' },
}

export function devicesFor(metric: Metric, totals: Totals | undefined): [string, string][] {
  const { per } = METRICS[metric]
  if (per === 'gpu') return totals?.gpus.map((g) => [g.name, shortGpu(g.name)]) ?? []
  if (per === 'disk') return totals?.disks.map((d) => [d.id, d.letters || d.name]) ?? []
  return []
}

export function describe(rule: Rule, totals: Totals | undefined): [string, string] {
  switch (rule.type) {
    case 'cap': {
      const when =
        rule.when.type === 'always'
          ? 'Always'
          : rule.when.type === 'fullScreen'
            ? 'While a full-screen app is open'
            : `While ${rule.when.name} runs`
      return [`Limit ${rule.name}`, `At most ${rule.percent}% CPU. ${when}`]
    }
    case 'alert': {
      const { name, unit, per } = METRICS[rule.metric]
      const device = devicesFor(rule.metric, totals).find(([id]) => id === rule.device)?.[1]
      const where = !per ? '' : rule.device === null ? `, any ${per === 'gpu' ? 'GPU' : 'disk'}` : `, ${device ?? 'a device that is not connected'}`
      return [`${name} above ${rule.above}${unit}`, `Warns after ${rule.seconds} seconds${where}`]
    }
    case 'leak':
      return ['An app keeps using more memory', 'Warns when an app grows for a long time without stopping']
  }
}
