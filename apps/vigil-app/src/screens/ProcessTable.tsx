import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { statusText } from '../lib/groups'
import { buildRows, type SortKey } from '../lib/order'
import { SECTION_NAME } from '../lib/sections'
import { ROW_HEIGHT, scrollToShow, visibleRange } from '../lib/virtual'
import { useStore } from '../state/store'
import { forceQuit } from '../state/ui'
import { ProcessRow } from './ProcessRow'

const COLUMNS: { key: SortKey; label: string; hint?: string }[] = [
  { key: 'name', label: 'Name' },
  { key: 'status', label: 'Status' },
  { key: 'cpu', label: 'CPU' },
  { key: 'gpu', label: 'GPU' },
  { key: 'mem', label: 'Memory' },
  { key: 'disk', label: 'Disk', hint: 'Files read and written, including from memory cache' },
  { key: 'net', label: 'Network' },
]

function useRows() {
  const groups = useStore((s) => s.groups)
  const sort = useStore((s) => s.sort)
  const query = useStore((s) => s.query)
  const expanded = useStore((s) => s.expanded)
  const searchCollapsed = useStore((s) => s.searchCollapsed)
  const [hovered, setHovered] = useState(false)
  const last = useRef({ signature: '', ranks: new Map<string, number>() })
  const signature = `${sort.key} ${sort.dir} ${query}`

  const rows = useMemo(() => {
    const held = hovered && last.current.signature === signature ? last.current.ranks : null
    return buildRows(groups ?? [], { sort, query, expanded, searchCollapsed, held })
  }, [groups, sort, query, expanded, searchCollapsed, hovered, signature])

  useLayoutEffect(() => {
    last.current = { signature, ranks: new Map(rows.map((r, i) => [r.key, i])) }
  }, [rows, signature])

  return { rows, setHovered }
}

export function ProcessTable() {
  const { rows, setHovered } = useRows()
  const sort = useStore((s) => s.sort)
  const sortBy = useStore((s) => s.sortBy)
  const selected = useStore((s) => s.selected)
  const select = useStore((s) => s.select)
  const toggle = useStore((s) => s.toggle)
  const reveal = useStore((s) => s.reveal)
  const revealed = useStore((s) => s.revealed)
  const query = useStore((s) => s.query)
  const helper = useStore((s) => s.helper)
  const starting = useStore((s) => s.history[s.history.length - 1]?.starting ?? false)
  const scroller = useRef<HTMLDivElement>(null)
  const [scrollTop, setScrollTop] = useState(0)
  const [viewport, setViewport] = useState(800)

  useLayoutEffect(() => {
    const el = scroller.current!
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(() => setViewport(el.clientHeight))
    observer.observe(el)
    return () => observer.disconnect()
  }, [])

  const show = (index: number) => {
    const el = scroller.current!
    const next = scrollToShow(index, el.scrollTop, el.clientHeight || viewport)
    if (next !== el.scrollTop) {
      el.scrollTop = next
      setScrollTop(next)
    }
  }

  useEffect(() => {
    if (!reveal) return
    const index = rows.findIndex((r) => r.key === selected)
    if (index >= 0) show(index)
    revealed()
  })

  const onKeyDown = (event: KeyboardEvent) => {
    if ((event.target as HTMLElement).closest('button') || !rows.length) return
    const items = rows.filter((r) => r.type !== 'section')
    const current = items.findIndex((r) => r.key === selected)
    const row = current < 0 ? undefined : items[current]
    const page = Math.max(1, Math.floor(viewport / ROW_HEIGHT) - 2)
    const moves: Record<string, number> = {
      ArrowDown: current + 1,
      ArrowUp: current - 1,
      PageDown: current + page,
      PageUp: current - page,
      Home: 0,
      End: items.length - 1,
    }
    if (event.key in moves) {
      event.preventDefault()
      const index = current < 0 ? 0 : Math.max(0, Math.min(items.length - 1, moves[event.key]))
      select(items[index].key)
      show(index === 0 ? 0 : rows.indexOf(items[index]))
    } else if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
      event.preventDefault()
      const open = event.key === 'ArrowRight'
      if (row?.type === 'group' && row.expanded !== open) toggle(row.group.id)
    } else if (event.key === 'Delete' && !event.repeat) {
      const { subject, closed } = useStore.getState()
      if (subject && !closed) void forceQuit(subject)
    }
  }

  const { start, end } = visibleRange(scrollTop, viewport, rows.length)
  const activeShown = rows.slice(start, end).some((r) => r.key === selected)

  return (
    <div className="table-scroll" ref={scroller} onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}>
      <table
        role="treegrid"
        aria-label="Processes"
        aria-rowcount={rows.length + 1}
        aria-activedescendant={activeShown ? `row-${selected}` : undefined}
        tabIndex={0}
        onKeyDown={onKeyDown}
      >
        <colgroup>
          {COLUMNS.map((c) => (
            <col key={c.key} className={`col-${c.key}`} />
          ))}
        </colgroup>
        <thead>
          <tr role="row">
            {COLUMNS.map((c) => {
              const active = sort.key === c.key
              return (
                <th
                  key={c.key}
                  scope="col"
                  role="columnheader"
                  className={`col-${c.key}`}
                  aria-sort={active ? (sort.dir < 0 ? 'descending' : 'ascending') : 'none'}
                >
                  <button type="button" className={active ? 'active' : undefined} title={c.key === 'disk' && helper ? 'Read from and written to your disks' : c.hint} onClick={() => sortBy(c.key)}>
                    {c.label}
                    {active && <span aria-hidden="true">{sort.dir < 0 ? ' ↓' : ' ↑'}</span>}
                  </button>
                </th>
              )
            })}
          </tr>
        </thead>
        <tbody onPointerEnter={() => setHovered(true)} onPointerLeave={() => setHovered(false)}>
          {start > 0 && (
            <tr className="spacer" aria-hidden="true">
              <td colSpan={COLUMNS.length} style={{ height: start * ROW_HEIGHT }} />
            </tr>
          )}
          {rows.slice(start, end).map((row, i) => {
            if (row.type === 'section') {
              return (
                <tr key={row.key} role="row" className="section" aria-rowindex={start + i + 2}>
                  <td role="gridcell" colSpan={COLUMNS.length}>
                    {SECTION_NAME[row.section]} <span className="num">{row.count}</span>
                  </td>
                </tr>
              )
            }
            const item = row.type === 'group' ? row.group : row.proc
            const count = row.type === 'group' ? row.group.members.length : 1
            return (
              <ProcessRow
                key={row.key}
                rowKey={row.key}
                groupId={row.type === 'group' ? row.group.id : row.proc.group}
                index={start + i}
                name={item.name}
                path={row.type === 'group' ? row.group.root.path : row.proc.path}
                pid={row.type === 'proc' ? row.proc.pid : null}
                status={statusText(item, count)}
                hung={item.hung}
                cpu={item.cpu}
                gpu={starting ? null : item.gpu}
                mem={item.mem}
                disk={item.disk}
                net={item.net}
                expandable={count > 1}
                expanded={row.type === 'group' && row.expanded}
                selected={row.key === selected}
                onSelect={select}
                onToggle={toggle}
              />
            )
          })}
          {end < rows.length && (
            <tr className="spacer" aria-hidden="true">
              <td colSpan={COLUMNS.length} style={{ height: (rows.length - end) * ROW_HEIGHT }} />
            </tr>
          )}
        </tbody>
      </table>
      {!rows.length && <p className="empty">{query ? 'No process matches that search.' : 'No processes to show.'}</p>}
    </div>
  )
}
