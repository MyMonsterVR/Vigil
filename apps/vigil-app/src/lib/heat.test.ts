import { heatOf, zonesOf } from './heat'

test('the same temperature means different things per part', () => {
  const cpu = { part: 'cpu', name: 'Temperature' } as const
  expect([45, 60, 80, 90].map((t) => heatOf(cpu, t).name)).toEqual(['Cool', 'Normal', 'Warm', 'Hot'])
  expect(heatOf({ part: 'disk', name: 'Temperature' }, 60).name).toBe('Warm')
  expect(heatOf({ part: 'gpu', name: 'Hot spot' }, 88).name).toBe('Normal')
  expect(zonesOf(cpu).reduce((sum, z) => sum + z.width, 0)).toBeCloseTo(100)
})
