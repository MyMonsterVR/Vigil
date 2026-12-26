import { totals } from '../test-fixtures'
import { deviceSeries, devicesOf } from './devices'

const disk = (id: string, letters: string, read: number) => ({ id, letters, name: `Model ${id}`, size: 2e12, read, write: 10, busy: 5, responseMs: 0, temp: null, kind: null, formatted: 0, free: 0, system: false, pageFile: false })

test('every disk is its own device, unlettered ones included', () => {
  const t = { ...totals(1), disks: [disk('1', 'C:', 90), disk('0', '', 0)] }
  expect(devicesOf('disk', t).map((d) => [d.label, d.value])).toEqual([
    ['C:', 100],
    ['Disk 0', 10],
  ])
  expect(devicesOf('cpu', t)).toEqual([])
})

test('a disk plugged in later starts at zero', () => {
  const history = [{ ...totals(1), disks: [] }, { ...totals(2), disks: [disk('3', 'E:', 40)] }]
  expect(deviceSeries('disk', '3', history)).toEqual([0, 50])
})

test('graphics card names drop the brand prefix', () => {
  const gpu = (name: string) => ({ id: name, name, usage: 1, memUsed: 0, memTotal: 1, memReserved: 0, sharedUsed: 0, sharedTotal: 0, engines: [], driverVersion: null, driverDate: null, directx: null, location: null, temp: null, hotSpot: null, memTemp: null, watts: null, fanRpm: null })
  const t = { ...totals(1), gpus: [gpu('AMD Radeon RX 9070 XT'), gpu('AMD Radeon(TM) Graphics'), gpu('NVIDIA GeForce RTX 4070')] }
  expect(devicesOf('gpu', t).map((d) => d.label)).toEqual(['RX 9070 XT', 'Graphics', 'RTX 4070'])
})
