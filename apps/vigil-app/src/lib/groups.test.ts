import { proc } from '../test-fixtures'
import { buildGroups, statusText } from './groups'

test('sums members and takes identity from the root', () => {
  const [g] = buildGroups([
    proc('2', { group: '1', name: 'child', cpu: 2, gpu: 70, suspended: true }),
    proc('1', { name: 'root', cpu: 3, gpu: 60, hung: true }),
  ])
  expect(g).toMatchObject({ name: 'root', cpu: 5, gpu: 100, threads: 8, hung: true, suspended: false, net: null })
})

test('falls back to the first member when the root is gone', () => {
  expect(buildGroups([proc('5', { group: '9' })])[0].root.id).toBe('5')
})

test('status priority', () => {
  const base = { hung: false, suspended: false, kind: 'user' as const }
  expect(statusText({ ...base, hung: true, suspended: true }, 3)).toBe('Not responding')
  expect(statusText({ ...base, suspended: true, kind: 'critical' })).toBe('Suspended')
  expect(statusText({ ...base, kind: 'protected' }, 3)).toBe('Protected')
  expect(statusText(base, 3)).toBe('3 processes')
  expect(statusText(base)).toBe('')
})
