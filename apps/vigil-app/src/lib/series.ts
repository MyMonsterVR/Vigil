import type { Totals } from '../ipc/types'
import type { Resource } from './resources'

export const HISTORY_LENGTH = 120
export const GAP_MS = 2500

export function totalOf(resource: Resource, t: Totals) {
  switch (resource) {
    case 'cpu':
      return t.cpu
    case 'gpu':
      return t.gpu
    case 'mem':
      return t.memUsed
    case 'disk':
      return t.diskRead + t.diskWrite
    case 'net':
      return t.netDown + t.netUp
  }
}

export function appendCapped<T>(list: readonly T[], item: T) {
  const next = list.length >= HISTORY_LENGTH ? list.slice(list.length - HISTORY_LENGTH + 1) : list.slice()
  next.push(item)
  return next
}

export function appendTotals(history: readonly Totals[], next: Totals) {
  return appendCapped(history[history.length - 1]?.starting ? history.slice(0, -1) : history, next)
}

export function hasGap(history: readonly Totals[], next: Totals) {
  const last = history[history.length - 1]
  return last === undefined || next.timeMs - last.timeMs > GAP_MS
}

export function sumAlignedEnd(series: readonly number[][]) {
  const length = series.reduce((n, s) => Math.max(n, s.length), 0)
  const sum = new Array<number>(length).fill(0)
  for (const s of series) {
    const offset = length - s.length
    for (let i = 0; i < s.length; i++) sum[offset + i] += s[i]
  }
  return sum.slice(-HISTORY_LENGTH)
}
