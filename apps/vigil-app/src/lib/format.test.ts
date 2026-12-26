import { formatCell, formatDisk, formatMem, formatNet, formatStarted, formatUptime, GB, KB, MB, tintPercent, trimCpuName } from './format'

test('memory switches to GB at 1024 MB', () => {
  expect(formatMem(410 * MB)).toBe('410 MB')
  expect(formatMem(1023.9 * MB)).toBe('1.0 GB')
  expect(formatMem(11.4 * GB)).toBe('11.4 GB')
})

test('disk uses bytes, network uses bits', () => {
  expect(formatDisk(2 * KB)).toBe('2.0 KB/s')
  expect(formatDisk(70 * MB)).toBe('70 MB/s')
  expect(formatDisk(1.5 * GB)).toBe('1.5 GB/s')
  expect(formatNet(1000)).toBe('8.0 Kbps')
  expect(formatNet(12_500_000)).toBe('100 Mbps')
  expect(formatNet(250_000_000)).toBe('2.0 Gbps')
})

test('unknown values are a dash and tiny ones are 0', () => {
  expect(formatCell('net', null)).toBe('–')
  expect(formatCell('cpu', 0.01)).toBe('0')
  expect(tintPercent('net', null)).toBe(0)
  expect(tintPercent('cpu', 0.01)).toBe(0)
  expect(tintPercent('cpu', 90)).toBe(55)
})

test('started shows the date only when not today', () => {
  const now = new Date(2026, 11, 25, 15, 0).getTime()
  expect(formatStarted(new Date(2026, 11, 25, 8, 5).getTime(), now)).toBe('08:05')
  expect(formatStarted(new Date(2026, 11, 3, 21, 40).getTime(), now)).toBe('03.12.2026 21:40')
  expect(formatStarted(0, now)).toBe('Unknown')
})

test('uptime and CPU name', () => {
  expect(formatUptime(90)).toBe('1 min')
  expect(formatUptime(3 * 86400 + 4 * 3600)).toBe('3 d 4 h')
  expect(trimCpuName('AMD Ryzen 7 7800X3D 8-Core Processor   ')).toBe('AMD Ryzen 7 7800X3D')
  expect(trimCpuName('AMD Ryzen 5 3600 Six-Core Processor')).toBe('AMD Ryzen 5 3600')
  expect(trimCpuName('Intel(R) Core(TM) i7-12700K')).toBe('Intel(R) Core(TM) i7-12700K')
})
