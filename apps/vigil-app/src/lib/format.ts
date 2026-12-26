import type { Resource } from './resources'

export const KB = 1024
export const MB = 1024 * KB
export const GB = 1024 * MB

const DASH = '–'

const short = (v: number) => (v < 9.95 ? v.toFixed(1) : String(Math.round(v)))

export const formatCpu = (v: number) => `${short(v)}%`
export const formatTemp = (v: number) => `${Math.round(v)} °C`
export const formatWatts = (v: number) => `${Math.round(v)} W`
export const formatPercent = (v: number) => `${Math.round(v)}%`

export function formatMem(bytes: number) {
  if (bytes < 1023.5 * MB) return `${Math.round(bytes / MB)} MB`
  return `${(bytes / GB).toFixed(1)} GB`
}

export function formatCache(bytes: number) {
  return bytes < MB ? `${Math.round(bytes / KB)} KB` : `${Number((bytes / MB).toFixed(1))} MB`
}

export const formatMs = (v: number) => `${v > 0 && v < 1 ? v.toFixed(2) : short(v)} ms`

export function formatDisk(bytesPerSecond: number) {
  if (bytesPerSecond < 52) return '0 KB/s'
  if (bytesPerSecond < 999.5 * KB) return `${short(bytesPerSecond / KB)} KB/s`
  if (bytesPerSecond < 999.5 * MB) return `${short(bytesPerSecond / MB)} MB/s`
  return `${short(bytesPerSecond / GB)} GB/s`
}

export function formatNet(bytesPerSecond: number) {
  const bits = bytesPerSecond * 8
  if (bits < 50) return '0 Kbps'
  if (bits < 999.5e3) return `${short(bits / 1e3)} Kbps`
  if (bits < 999.5e6) return `${short(bits / 1e6)} Mbps`
  return `${short(bits / 1e9)} Gbps`
}

export const FORMAT: Record<Resource, (v: number) => string> = {
  cpu: formatCpu,
  gpu: formatPercent,
  mem: formatMem,
  disk: formatDisk,
  net: formatNet,
}

const ZERO_BELOW: Record<Resource, number> = { cpu: 0.05, gpu: 0.5, mem: MB / 2, disk: 100, net: 16 }

export const isZero = (resource: Resource, v: number) => v < ZERO_BELOW[resource]

export function formatCell(resource: Resource, v: number | null) {
  if (v === null) return DASH
  return isZero(resource, v) ? '0' : FORMAT[resource](v)
}

const TINT_REFERENCE: Record<Resource, number> = {
  cpu: 45,
  gpu: 100,
  mem: 12 * GB,
  disk: 90 * MB,
  net: 750e6 / 8,
}

export function tintPercent(resource: Resource, v: number | null) {
  if (v === null || isZero(resource, v)) return 0
  return Math.round(7 + Math.sqrt(Math.min(1, v / TINT_REFERENCE[resource])) * 48)
}

export function formatGb(used: number, total: number) {
  return `${(used / GB).toFixed(1)} of ${(total / GB).toFixed(1)} GB`
}

export function formatSize(bytes: number) {
  if (bytes <= 0) return 'Unknown'
  return bytes >= 999.5e9 ? `${Number((bytes / 1e12).toFixed(1))} TB` : `${Math.round(bytes / 1e9)} GB`
}

export function formatLink(bitsPerSecond: number) {
  if (bitsPerSecond <= 0) return 'Unknown'
  return bitsPerSecond >= 1e9 ? `${Number((bitsPerSecond / 1e9).toFixed(1))} Gbps` : `${Math.round(bitsPerSecond / 1e6)} Mbps`
}

export const formatCount = (n: number) => (n < 1000 ? String(n) : `${(n / 1000).toFixed(1)}K`)

export function formatGhz(mhz: number) {
  if (mhz <= 0) return DASH
  return `${(mhz / 1000).toFixed(2)} GHz`
}

export function formatUptime(seconds: number) {
  const minutes = Math.floor(seconds / 60)
  const hours = Math.floor(minutes / 60)
  const days = Math.floor(hours / 24)
  if (days > 0) return `${days} d ${hours % 24} h`
  if (hours > 0) return `${hours} h ${minutes % 60} min`
  return `${minutes} min`
}

const two = (n: number) => String(n).padStart(2, '0')

export function formatStarted(startedMs: number, nowMs: number) {
  if (startedMs <= 0) return 'Unknown'
  const d = new Date(startedMs)
  const time = `${two(d.getHours())}:${two(d.getMinutes())}`
  if (d.toDateString() === new Date(nowMs).toDateString()) return time
  return `${two(d.getDate())}.${two(d.getMonth() + 1)}.${d.getFullYear()} ${time}`
}

export function formatClock(ms: number, seconds = false) {
  const d = new Date(ms)
  return `${two(d.getHours())}:${two(d.getMinutes())}${seconds ? `:${two(d.getSeconds())}` : ''}`
}

export function formatDay(ms: number) {
  const d = new Date(ms)
  return `${two(d.getDate())}.${two(d.getMonth() + 1)}`
}

export const trimCpuName = (name: string) => name.replace(/\s+[\w-]+-Core Processor\s*$/i, '').trim()
