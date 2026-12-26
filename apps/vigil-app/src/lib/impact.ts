import type { StartupImpact, StartupItem } from '../ipc/types'
import { formatMem, MB } from './format'

export function impactOf(item: StartupItem, impacts: StartupImpact[]) {
  const path = item.path?.toLowerCase()
  const found = impacts.filter((i) => i.path.toLowerCase() === path)
  if (!path || !found.length) return null
  const cpuMs = Math.max(...found.map((i) => i.cpuMs))
  const disk = Math.max(...found.map((i) => i.disk))
  const level = cpuMs > 1000 || disk > 3 * MB ? 'High' : cpuMs > 300 || disk > 0.3 * MB ? 'Medium' : 'Low'
  return { level, detail: `${(cpuMs / 1000).toFixed(1)} s of CPU time, ${formatMem(disk)} from disk` }
}
