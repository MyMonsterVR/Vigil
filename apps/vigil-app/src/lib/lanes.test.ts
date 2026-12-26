import type { AppUse } from '../ipc/types'
import { explain } from './explain'
import { impactOf } from './impact'
import { headline, lanePath } from './lanes'
import { problemText } from './problem'

test('gaps in history break the line', () => {
  expect(lanePath([null, 50, 50, null, 0], 100)).toBe('M1 51.0h.01L2 51.0M4 98.0h.01')
})

test('the headline names the app that used the most', () => {
  const app = (name: string, cpu: number): AppUse => ({ name, count: 1, cpu, gpu: 0, mem: 0, disk: 0, net: null })
  expect(headline([app('A', 1), app('B', 5)], 'cpu')).toBe('B used the most CPU')
  expect(headline([app('A', 1)], 'net')).toBe('No network use recorded')
})

test('startup impact follows what Windows measured', () => {
  const item = { path: 'C:\\A.exe' } as Parameters<typeof impactOf>[0]
  expect(impactOf(item, [{ path: 'c:\\a.exe', cpuMs: 400, disk: 0 }])?.level).toBe('Medium')
  expect(impactOf(item, [])).toBeNull()
})

test('unknown programs are not explained with guesses', () => {
  expect(explain({ exe: 'thing.exe', company: null, path: 'C:\\thing.exe', service: false })).toBe(
    'Vigil has no description of this program. Its file does not say who made it.',
  )
})

test('refusals read as sentences', () => {
  expect(problemText({ reason: 'failed', message: 'No luck' })).toBe('No luck.')
  expect(problemText('Offline')).toBe('Offline.')
})
