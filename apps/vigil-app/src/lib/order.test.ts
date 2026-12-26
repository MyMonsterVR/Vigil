import { proc } from '../test-fixtures'
import { buildGroups } from './groups'
import { buildRows, nextSort, type RowOptions } from './order'

const groups = buildGroups([
  proc('1', { name: 'alpha', cpu: 1 }),
  proc('2', { name: 'beta', cpu: 9 }),
  proc('3', { name: 'gamma', cpu: 0, hung: true }),
  proc('4', { group: '1', name: 'alpha', exe: 'helper.exe', pid: 4444, company: 'Other Co', cpu: 20 }),
])

const options: RowOptions = {
  sort: { key: 'cpu', dir: -1 },
  query: '',
  expanded: new Set(),
  searchCollapsed: new Set(),
  held: null,
}

const keys = (over: Partial<RowOptions> = {}, list = groups) => buildRows(list, { ...options, ...over }).flatMap((r) => (r.type === 'section' ? [] : r.key))

test('hung groups come first in either direction', () => {
  expect(keys()).toEqual(['g:3', 'g:1', 'g:2'])
  expect(keys({ sort: { key: 'cpu', dir: 1 } })).toEqual(['g:3', 'g:2', 'g:1'])
})

test('held order stays, new groups go last and dead ones vanish', () => {
  const held = new Map([
    ['g:2', 0],
    ['g:1', 1],
  ])
  const next = buildGroups([proc('1', { cpu: 50 }), proc('7', { cpu: 99 }), proc('2', { cpu: 0 })])
  expect(keys({ held }, next)).toEqual(['g:2', 'g:1', 'g:7'])
})

test('expanded groups list their children', () => {
  expect(keys({ expanded: new Set(['1']) })).toEqual(['g:3', 'g:1', 'p:4', 'p:1', 'g:2'])
})

test.each(['helper', '4444', 'other co'])('search for %s finds a child and opens its group', (query) => {
  expect(keys({ query })).toEqual(['g:1', 'p:4'])
  expect(keys({ query, searchCollapsed: new Set(['1']) })).toEqual(['g:1'])
})

test('text columns start ascending, numbers descending', () => {
  expect(nextSort({ key: 'cpu', dir: -1 }, 'name')).toEqual({ key: 'name', dir: 1 })
  expect(nextSort({ key: 'name', dir: 1 }, 'name')).toEqual({ key: 'name', dir: -1 })
  expect(nextSort({ key: 'name', dir: 1 }, 'mem')).toEqual({ key: 'mem', dir: -1 })
})

test('sections split apps, background and Windows, and sort inside', () => {
  const windows = 'C:\\Windows\\System32\\svchost.exe'
  const list = buildGroups([
    proc('1', { cpu: 90, path: windows, company: 'Microsoft Corporation', kind: 'system' }),
    proc('2', { cpu: 50 }),
    proc('3', { cpu: 1, hasWindow: true }),
    proc('4', { cpu: 5, hasWindow: true, path: windows, company: 'Microsoft Corporation' }),
    proc('5', { cpu: 0, path: null, kind: 'critical' }),
    proc('6', { cpu: 0, path: 'C:\\Windows\\System32\\rgb.exe', company: 'Lumen Labs' }),
  ])
  const all = buildRows(list, options).map((r) => (r.type === 'section' ? `${r.section} ${r.count}` : r.key))
  expect(all).toEqual(['apps 2', 'g:4', 'g:3', 'background 2', 'g:2', 'g:6', 'windows 2', 'g:1', 'g:5'])
})
