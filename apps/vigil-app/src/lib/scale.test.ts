import { MB } from './format'
import { graphMax, niceMax } from './scale'

test('rounds up to 1, 2 or 5 steps', () => {
  expect(niceMax(3, 1)).toBe(5)
  expect(niceMax(11, 10)).toBe(20)
  expect(niceMax(100, 10)).toBe(100)
  expect(niceMax(501, 10)).toBe(1000)
})

test('graph maxima and floors', () => {
  expect(graphMax('cpu', [12], 0)).toBe(100)
  expect(graphMax('mem', [1], 64)).toBe(64)
  expect(graphMax('disk', [0], 0)).toBe(10 * MB)
  expect(graphMax('disk', [71 * MB], 0)).toBe(100 * MB)
  expect(graphMax('net', [], 0)).toBe((10 * 1e6) / 8)
})
