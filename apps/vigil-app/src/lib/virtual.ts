export const ROW_HEIGHT = 38
export const HEADER_HEIGHT = 35

export function visibleRange(scrollTop: number, viewport: number, count: number, overscan = 6) {
  const first = Math.floor(scrollTop / ROW_HEIGHT)
  const start = Math.max(0, Math.min(first, count - 1) - overscan)
  const end = Math.min(count, first + Math.ceil(viewport / ROW_HEIGHT) + overscan)
  return { start, end }
}

export function scrollToShow(index: number, scrollTop: number, viewport: number) {
  const top = index * ROW_HEIGHT
  const body = viewport - HEADER_HEIGHT
  if (top < scrollTop) return top
  if (top + ROW_HEIGHT > scrollTop + body) return top + ROW_HEIGHT - body
  return scrollTop
}
