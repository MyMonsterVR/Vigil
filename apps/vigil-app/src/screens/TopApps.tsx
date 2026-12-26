import { AppIcon } from '../components/AppIcon'
import { formatCpu, formatMem, FORMAT, isZero } from '../lib/format'
import { topGroups } from '../lib/groups'
import { RC, type Resource } from '../lib/resources'
import { useStore } from '../state/store'
import './TopApps.css'

const TITLE: Record<Resource, string> = {
  cpu: 'Using the most CPU',
  gpu: 'Using the most graphics power',
  mem: 'Using the most memory',
  disk: 'Reading and writing the most, all disks',
  net: 'Using the network the most',
}

export function TopApps({ resource, count }: { resource: Resource; count: number }) {
  const groups = useStore((s) => s.groups)
  const helper = useStore((s) => s.helper)
  const open = useStore((s) => s.openInProcesses)
  if (!groups) return null
  const unknown = resource === 'net' && !helper
  const top = unknown ? [] : topGroups(groups, resource, count).filter((g) => !isZero(resource, g[resource] ?? 0))
  const max = top[0]?.[resource] || 1
  return (
    <section className="card busiest" style={{ minHeight: 60 + count * 30 }}>
      <h2>{resource === 'disk' && !helper ? 'Reading and writing the most, cached files included' : TITLE[resource]}</h2>
      {!top.length && <p className="mu">{unknown ? 'Network use per app needs the admin helper.' : 'Nothing is using it right now.'}</p>}
      {top.map((g) => {
        const value = g[resource] ?? 0
        return (
          <button key={g.id} type="button" onClick={() => open(g.id, resource)}>
            <span className="with-icon">
              <AppIcon path={g.root.path} />
              <span className="busy-name">{g.name}</span>
            </span>
            <span className="busy-bar">
              <i style={{ width: `${(value / max) * 100}%`, background: RC[resource].color }} />
            </span>
            <span className="num">{FORMAT[resource](value)}</span>
            <span className="num mu">{resource === 'mem' ? formatCpu(g.cpu) : formatMem(g.mem)}</span>
          </button>
        )
      })}
    </section>
  )
}
