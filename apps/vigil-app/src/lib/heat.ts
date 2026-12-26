import type { Sensor } from '../ipc/types'

export const HEAT = [
  { name: 'Cool', color: '#4aa8f0' },
  { name: 'Normal', color: '#53c556' },
  { name: 'Warm', color: '#e9ad2f' },
  { name: 'Hot', color: '#f0605d' },
] as const

export const SCALE_TOP = 115

const LIMITS: Record<Sensor['part'], [number, number, number]> = {
  cpu: [50, 75, 88],
  gpu: [50, 75, 88],
  disk: [40, 55, 68],
}

function limitsOf({ part, name }: Pick<Sensor, 'part' | 'name'>): [number, number, number] {
  if (name === 'Hot spot') return [60, 90, 103]
  if (name === 'Memory temperature') return [60, 88, 98]
  return LIMITS[part]
}

export function heatOf(sensor: Pick<Sensor, 'part' | 'name'>, celsius: number) {
  return HEAT[limitsOf(sensor).filter((limit) => celsius >= limit).length]
}

export function zonesOf(sensor: Pick<Sensor, 'part' | 'name'>) {
  const edges = [0, ...limitsOf(sensor), SCALE_TOP]
  return HEAT.map(({ color }, i) => ({ color, width: ((edges[i + 1] - edges[i]) / SCALE_TOP) * 100 }))
}
