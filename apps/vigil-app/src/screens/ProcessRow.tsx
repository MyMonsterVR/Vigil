import { memo } from 'react'
import { AppIcon } from '../components/AppIcon'
import { Icon } from '../components/Icon'
import { formatCell, isZero, tintPercent } from '../lib/format'
import { RC, type Resource } from '../lib/resources'

export interface RowProps {
  rowKey: string
  groupId: string
  index: number
  name: string
  path: string | null
  pid: number | null
  status: string
  hung: boolean
  cpu: number
  gpu: number | null
  mem: number
  disk: number
  net: number | null
  expandable: boolean
  expanded: boolean
  selected: boolean
  onSelect: (key: string) => void
  onToggle: (groupId: string) => void
}

function Cell({ resource, value }: { resource: Resource; value: number | null }) {
  const tint = tintPercent(resource, value)
  return (
    <td
      role="gridcell"
      className={`num${value === null || isZero(resource, value) ? ' zero' : ''}`}
      title={value === null && resource === 'net' ? 'Needs the admin helper' : undefined}
      style={tint ? { background: `color-mix(in srgb, ${RC[resource].color} ${tint}%, transparent)` } : undefined}
    >
      {formatCell(resource, value)}
    </td>
  )
}

export const ProcessRow = memo(function ProcessRow(p: RowProps) {
  const child = p.pid !== null
  const wide = child && !p.status
  return (
    <tr
      id={`row-${p.rowKey}`}
      role="row"
      className={[p.selected && 'selected', child && 'child'].filter(Boolean).join(' ') || undefined}
      aria-rowindex={p.index + 2}
      aria-level={child ? 2 : 1}
      aria-selected={p.selected}
      aria-expanded={p.expandable ? p.expanded : undefined}
      onClick={() => p.onSelect(p.rowKey)}
    >
      <th role="rowheader" scope="row" colSpan={wide ? 2 : undefined}>
        <span className="name-cell">
          {p.expandable ? (
            <button
              type="button"
              tabIndex={-1}
              className="chevron"
              aria-label={`${p.expanded ? 'Hide' : 'Show'} processes of ${p.name}`}
              onClick={(e) => {
                e.stopPropagation()
                p.onToggle(p.groupId)
              }}
            >
              <Icon name="chevron" size={14} />
            </button>
          ) : (
            <span className="chevron" />
          )}
          <AppIcon path={p.path} />
          <span className="name" title={p.name}>
            {p.name}
          </span>
          {child && <span className="pid num">{p.pid}</span>}
        </span>
      </th>
      {!wide && (
        <td role="gridcell" className={`status${p.hung ? ' warn' : ''}`}>
          {p.status}
        </td>
      )}
      <Cell resource="cpu" value={p.cpu} />
      <Cell resource="gpu" value={p.gpu} />
      <Cell resource="mem" value={p.mem} />
      <Cell resource="disk" value={p.disk} />
      <Cell resource="net" value={p.net} />
    </tr>
  )
})
