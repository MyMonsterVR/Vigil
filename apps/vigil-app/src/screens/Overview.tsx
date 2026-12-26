import type { MachineInfo, Totals } from '../ipc/types'
import { Chart } from '../components/Chart'
import { deviceSeries, devicesOf } from '../lib/devices'
import { FORMAT, formatCount, formatGhz, formatMem, formatNet, formatPercent, formatTemp, formatUptime, formatWatts, trimCpuName } from '../lib/format'
import { RC, RESOURCES, type Resource } from '../lib/resources'
import { graphMax } from '../lib/scale'
import { totalOf } from '../lib/series'
import { useStore } from '../state/store'
import { openFreeMemory } from '../state/ui'
import { RuleRow, useRules } from './Rules'
import { TopApps } from './TopApps'
import './Overview.css'

function facts(resource: Resource, t: Totals, info: MachineInfo): [string, string][] {
  switch (resource) {
    case 'cpu':
      return [
        ...(t.cpuTemp === null ? [] : [['Temperature', formatTemp(t.cpuTemp)] as [string, string]]),
        ...(t.cpuWatts === null ? [] : [['Power', formatWatts(t.cpuWatts)] as [string, string]]),
        ['Speed', formatGhz(t.cpuMhz)],
        ['Processes', formatCount(t.processes)],
        ['Threads', formatCount(t.threads)],
        ['Up time', formatUptime(t.uptimeS)],
      ]
    case 'mem':
      return [
        ['Available', formatMem(Math.max(0, info.memTotal - t.memUsed))],
        ['Cached', formatMem(t.memCached)],
      ]
    default:
      return devicesOf(resource, t).map((d) => [d.label, d.summary])
  }
}

const waiting = (resource: Resource, t: Totals) => t.starting && (resource === 'gpu' || resource === 'disk')

function subline(resource: Resource, t: Totals, info: MachineInfo) {
  if (waiting(resource, t)) return 'Reading…'
  const devices = devicesOf(resource, t)
  const busiest = devices.reduce((a, b) => (b.value > a.value ? b : a), devices[0])
  switch (resource) {
    case 'cpu':
      return t.cpuTemp === null ? formatGhz(t.cpuMhz) : `${formatTemp(t.cpuTemp)}, ${formatGhz(t.cpuMhz)}`
    case 'gpu': {
      const gpu = t.gpus.find((g) => g.id === busiest?.id)
      if (!gpu) return 'No graphics card found'
      return gpu.temp === null ? busiest.label : `${busiest.label}, ${formatTemp(gpu.temp)}`
    }
    case 'mem':
      return `${formatMem(Math.max(0, info.memTotal - t.memUsed))} available`
    case 'disk': {
      const disk = t.disks.reduce((a, b) => (b.busy > a.busy ? b : a), t.disks[0])
      if (!disk) return 'No disks found'
      const name = devices.length > 1 ? `${devices.find((d) => d.id === disk.id)?.label} ` : ''
      return `${name}${formatPercent(disk.busy)} active`
    }
    case 'net':
      return devices.length ? `${formatNet(t.netUp)} up` : 'Not connected'
  }
}

const Dot = ({ resource }: { resource: Resource }) => <i className="dot" style={{ background: RC[resource].color }} />

function Hero({ history, info }: { history: Totals[]; info: MachineInfo }) {
  const focus = useStore((s) => s.focus)
  const chosen = useStore((s) => s.devices[focus])
  const setDevice = useStore((s) => s.setDevice)
  const now = history[history.length - 1]
  const devices = devicesOf(focus, now)
  const device = devices.length === 1 ? devices[0] : devices.find((d) => d.id === chosen)
  const values = device ? deviceSeries(focus, device.id, history) : history.map((t) => totalOf(focus, t))
  const max = graphMax(focus, values, info.memTotal)
  const hardware = focus === 'cpu' ? trimCpuName(info.cpuName) : device?.hardware
  return (
    <section className="card hero" aria-label={RC[focus].name}>
      <div className="hero-head">
        <h2>{RC[focus].name}, last 2 minutes</h2>
        <span className="hardware">{hardware}</span>
        {devices.length > 1 && (
          <div className="devices" role="group" aria-label={`Choose ${RC[focus].name}`}>
            {[{ id: undefined, label: focus === 'gpu' ? 'Busiest' : 'All' }, ...devices].map((d) => (
              <button
                key={d.id ?? 'all'}
                type="button"
                aria-pressed={d.id === device?.id}
                onClick={() => setDevice(focus, d.id)}
              >
                {d.label}
              </button>
            ))}
          </div>
        )}
      </div>
      <div className="hero-stats">
        <div className="big num">{waiting(focus, now) ? '–' : FORMAT[focus](device ? device.value : totalOf(focus, now))}</div>
        <dl>
          {(device?.facts ?? facts(focus, now, info)).map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd className="num">{value}</dd>
            </div>
          ))}
        </dl>
      </div>
      <div className="hero-scale num">{FORMAT[focus](max)}</div>
      <Chart
        key={`${focus} ${device?.id}`}
        className="hero-chart"
        values={values}
        max={max}
        color={RC[focus].color}
        format={FORMAT[focus]}
        label={`${RC[focus].name} over the last 2 minutes`}
        fill={0.13}
        grid
      />
      <div className="axis">
        <span>2 min ago</span>
        <span>1 min ago</span>
        <span>Now</span>
      </div>
    </section>
  )
}

function Cards({ history, info }: { history: Totals[]; info: MachineInfo }) {
  const focus = useStore((s) => s.focus)
  const setFocus = useStore((s) => s.setFocus)
  const now = history[history.length - 1]
  return (
    <div className="cards">
      {RESOURCES.filter((r) => r !== focus).map((r) => {
        const values = history.map((t) => totalOf(r, t))
        return (
          <button key={r} type="button" className="card" onClick={() => setFocus(r)}>
            <span className="card-title">
              <Dot resource={r} />
              {RC[r].name}
            </span>
            <span className="card-value num">{waiting(r, now) ? '–' : FORMAT[r](totalOf(r, now))}</span>
            <span className="card-sub">{subline(r, now, info)}</span>
            <Chart
              className="card-chart"
              values={values}
              max={graphMax(r, values, info.memTotal)}
              color={RC[r].color}
              format={FORMAT[r]}
              label={`${RC[r].name} over the last 2 minutes`}
              fill={0.12}
            />
          </button>
        )
      })}
    </div>
  )
}

function RulesCard() {
  const rules = useRules()
  const go = useStore((s) => s.go)
  return (
    <section className="card rules-card">
      <h2>Rules</h2>
      {rules?.length === 0 && <p className="mu">Rules can hold back a heavy app, or warn you when something runs hot.</p>}
      <div className="rules-list">{rules?.slice(0, 4).map((view) => <RuleRow key={view.rule.id} view={view} />)}</div>
      <button type="button" className="btn" onClick={() => go('rules')}>
        {rules && rules.length > 4 ? `See all ${rules.length} rules` : 'Add rule'}
      </button>
    </section>
  )
}

export function Overview() {
  const history = useStore((s) => s.history)
  const info = useStore((s) => s.info)
  const groups = useStore((s) => s.groups)
  const findSlow = useStore((s) => s.findSlow)
  const focus = useStore((s) => s.focus)
  if (!info || !groups || !history.length) return null
  return (
    <div className="page overview">
      <div className="page-head">
        <h1>Overview</h1>
        <button type="button" className="btn" onClick={openFreeMemory}>
          Free up memory
        </button>
        <button type="button" className="btn primary" onClick={findSlow}>
          Find what’s slow
        </button>
      </div>
      <div className="top-row">
        <Hero history={history} info={info} />
        <RulesCard />
      </div>
      <Cards history={history} info={info} />
      <TopApps resource={focus} count={4} />
    </div>
  )
}
