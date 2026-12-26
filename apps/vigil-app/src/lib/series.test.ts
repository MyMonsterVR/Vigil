import { totals } from '../test-fixtures'
import { appendCapped, appendTotals, sumAlignedEnd } from './series'
import { scrollToShow, visibleRange } from './virtual'

test('keeps the last 120 samples', () => {
  const full = Array.from({ length: 120 }, (_, i) => i)
  const next = appendCapped(full, 120)
  expect(next).toHaveLength(120)
  expect(next[0]).toBe(1)
  expect(full).toHaveLength(120)
})

test('sums histories aligned at the newest sample', () => {
  expect(sumAlignedEnd([[1, 2, 3], [10], []])).toEqual([1, 2, 13])
})

test('renders only a window of rows and stays in bounds', () => {
  expect(visibleRange(0, 380, 500)).toEqual({ start: 0, end: 16 })
  expect(visibleRange(38 * 100, 380, 500)).toEqual({ start: 94, end: 116 })
  expect(visibleRange(38 * 400, 380, 3)).toEqual({ start: 0, end: 3 })
  expect(scrollToShow(0, 200, 400)).toBe(0)
  expect(scrollToShow(20, 0, 415)).toBe(21 * 38 - 380)
})

test('a reading taken while counters open is replaced by the next one', () => {
  const list = appendTotals([{ ...totals(1), starting: true }], totals(2))
  expect(appendTotals(list, totals(3)).map((t) => t.timeMs)).toEqual([2, 3])
})
