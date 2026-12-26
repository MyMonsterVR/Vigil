import type { AppUse, Lane, LaneKind } from '../ipc/types'
import { shortGpu } from './devices'
import { formatCpu, formatDisk, formatMem, formatNet, formatPercent, formatTemp } from './format'
import { RC } from './resources'
import { graphMax } from './scale'

const KINDS: Record<LaneKind, { name: string; color: string; format: (v: number) => string }> = {
  cpu: { name: 'CPU', color: RC.cpu.color, format: formatCpu },
  cpuTemp: { name: 'CPU temp', color: RC.cpu.color, format: formatTemp },
  mem: { name: 'Memory', color: RC.mem.color, format: formatMem },
  gpu: { name: 'GPU', color: RC.gpu.color, format: formatPercent },
  gpuTemp: { name: 'GPU temp', color: RC.gpu.color, format: formatTemp },
  disk: { name: 'Disk', color: RC.disk.color, format: formatDisk },
  diskTemp: { name: 'Disk temp', color: RC.disk.color, format: formatTemp },
  net: { name: 'Network', color: RC.net.color, format: formatNet },
}

export const TEMPERATURES: ReadonlySet<LaneKind> = new Set(['cpuTemp', 'gpuTemp', 'diskTemp'])

export function laneLook(lane: Lane, memTotal: number) {
  const kind = KINDS[lane.kind]
  const values = lane.values.filter((v) => v !== null)
  const max =
    lane.kind === 'disk' || lane.kind === 'net' ? graphMax(lane.kind, values, 0) : lane.kind === 'mem' ? memTotal || 1 : 100
  return { ...kind, max, device: lane.kind.startsWith('gpu') && lane.device ? shortGpu(lane.device) : lane.device }
}

export function lanePath(values: readonly (number | null)[], max: number) {
  let path = ''
  let drawing = false
  values.forEach((v, i) => {
    if (v !== null) path += `${drawing ? 'L' : 'M'}${i} ${(98 - Math.min(1, v / max) * 94).toFixed(1)}${drawing ? '' : 'h.01'}`
    drawing = v !== null
  })
  return path
}

export type AppMetric = 'cpu' | 'gpu' | 'mem' | 'disk' | 'net'

export function headline(apps: readonly AppUse[], metric: AppMetric) {
  const top = [...apps].sort((a, b) => (b[metric] ?? 0) - (a[metric] ?? 0))[0]
  if (!top?.[metric]) return `No ${RC[metric].name === 'CPU' || RC[metric].name === 'GPU' ? RC[metric].name : RC[metric].name.toLowerCase()} use recorded`
  const what = { cpu: 'the most CPU', gpu: 'the most GPU', mem: 'the most memory', disk: 'the disks the most', net: 'the network the most' }
  return `${top.name} used ${what[metric]}`
}
