import { MB } from './format'
import type { Resource } from './resources'

export function niceMax(peak: number, floor: number) {
  const value = Math.max(peak, floor)
  const power = 10 ** Math.floor(Math.log10(value))
  for (const step of [1, 2, 5]) if (step * power >= value) return step * power
  return 10 * power
}

const MBPS = 1e6 / 8

export function graphMax(resource: Resource, values: number[], memTotal: number) {
  if (resource === 'cpu' || resource === 'gpu') return 100
  if (resource === 'mem') return memTotal || 1
  const unit = resource === 'disk' ? MB : MBPS
  const peak = values.reduce((a, b) => Math.max(a, b), 0)
  return niceMax(peak / unit, 10) * unit
}
