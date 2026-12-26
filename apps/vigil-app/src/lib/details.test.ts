import type { GpuUse, NetUse } from '../ipc/types'
import { totals } from '../test-fixtures'
import { deviceDetails, enginesOf, memorySlices } from './details'

const gpu = (engines: GpuUse['engines']): GpuUse => ({
  id: 'a', name: 'Card', usage: 0, memUsed: 0, memTotal: 16 * 1024 ** 3, memReserved: 0, sharedUsed: 0, sharedTotal: 0, engines,
  driverVersion: null, driverDate: null, directx: null, location: null, temp: null, hotSpot: null, memTemp: null, watts: null, fanRpm: null,
})

test('GPU engines keep a fixed order and unknown ones only show once used', () => {
  const history = [
    { ...totals(1), gpus: [gpu([{ name: 'Timer', usage: 0 }, { name: 'Copy', usage: 5 }, { name: 'Security', usage: 3 }])] },
    { ...totals(2), gpus: [gpu([{ name: '3D', usage: 9 }])] },
  ]
  expect(enginesOf('a', history)).toEqual([
    { name: '3D', values: [0, 9] },
    { name: 'Copy', values: [5, 0] },
    { name: 'Security', values: [3, 0] },
  ])
})

test('unknown values are left out, not shown empty', () => {
  const t = { ...totals(1), gpus: [gpu([])] }
  expect(deviceDetails('gpu', 'a', t).specs).toEqual([])
  expect(deviceDetails('gpu', 'gone', t)).toEqual({ live: [], specs: [] })
  const net: NetUse = { id: 'n', name: 'Ethernet', hardware: 'X', down: 0, up: 0, linkBps: 1e9, kind: 'Ethernet', ipv4: ['10.0.0.2'], ipv6: [], dnsName: null, wifiName: null, wifiBars: null }
  expect(deviceDetails('net', 'n', { ...t, nets: [net] }).specs).toEqual([['Adapter', 'Ethernet'], ['Connection type', 'Ethernet'], ['IPv4 address', '10.0.0.2']])
})

test('memory slices add up to all memory', () => {
  const t = { ...totals(1), memUsed: 60, memAvailable: 40, memModified: 10, memFree: 15 }
  expect(memorySlices(t).map((s) => s.bytes)).toEqual([50, 10, 25, 15])
  expect(memorySlices({ ...t, memFree: null })).toEqual([])
})
