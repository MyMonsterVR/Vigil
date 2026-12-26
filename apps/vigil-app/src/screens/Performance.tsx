import { memo, useState, type ReactNode } from 'react'
import { Chart } from '../components/Chart'
import type { MachineInfo, Totals } from '../ipc/types'
import { cpuDetails, deviceDetails, enginesOf, memoryDetails, memorySlices, type Details, type Fact } from '../lib/details'
import { deviceSeries, devicesOf } from '../lib/devices'
import { FORMAT, formatCpu, formatGhz, formatMem, formatNet, formatPercent, formatTemp, trimCpuName } from '../lib/format'
import { RC, type Resource } from '../lib/resources'
import { graphMax } from '../lib/scale'
import { totalOf } from '../lib/series'
import { useStore } from '../state/store'
import { TopApps } from './TopApps'
import './Performance.css'

function Facts({ facts }: { facts: Fact[] }) {
  return (
    <dl className="facts">
      {facts.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd className="num">{value}</dd>
        </div>
      ))}
    </dl>
  )
}

function Specs({ specs }: { specs: Fact[] }) {
  return (
    <dl className="specs">
      {specs.map(([label, value]) => (
        <div key={`${label} ${value}`}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  )
}

function DetailList({ live, specs }: Details) {
  return (
    <>
      <Facts facts={live} />
      {specs.length > 0 && <Specs specs={specs} />}
    </>
  )
}

function Graph({ title, now, children }: { title: string; now: string; children: ReactNode }) {
  return (
    <figure>
      <figcaption>
        <span>{title}</span>
        <span className="num">{now}</span>
      </figcaption>
      {children}
    </figure>
  )
}

const Thread = memo(function Thread({ index, history }: { index: number; history: Totals[] }) {
  const values = history.map((t) => t.cores[index] ?? 0)
  const now = values[values.length - 1] ?? 0
  return (
    <Graph title={`Thread ${index}`} now={formatPercent(now)}>
      <Chart className="framed" values={values} max={100} color={RC.cpu.color} format={formatCpu} label={`Thread ${index}`} grid />
    </Graph>
  )
})

function Cpu({ history, info }: { history: Totals[]; info: MachineInfo }) {
  const t = history[history.length - 1]
  return (
    <section className="card device">
      <h2>
        {trimCpuName(info.cpuName)}, {info.logicalCpus} threads
      </h2>
      <div className="threads">
        {t.cores.map((_, i) => (
          <Thread key={i} index={i} history={history} />
        ))}
      </div>
      <DetailList {...cpuDetails(t, info)} />
    </section>
  )
}

const SLICE_OPACITY = [1, 0.65, 0.35, 0.08]

function MemoryMap({ now }: { now: Totals }) {
  const slices = memorySlices(now)
  if (!slices.length) return null
  return (
    <div className="memory-map">
      <h3>Where it goes</h3>
      <div className="memory-bar" aria-hidden="true">
        {slices.map((s, i) => (
          <span key={s.name} title={`${s.name}: ${formatMem(s.bytes)}. ${s.about}.`} style={{ flexGrow: s.bytes }}>
            <i style={{ background: RC.mem.color, opacity: SLICE_OPACITY[i] }} />
          </span>
        ))}
      </div>
      <ul>
        {slices.map((s, i) => (
          <li key={s.name} title={`${s.about}.`}>
            <span>
              <i style={{ background: RC.mem.color, opacity: SLICE_OPACITY[i] }} />
            </span>
            {s.name}
            <b className="num">{formatMem(s.bytes)}</b>
          </li>
        ))}
      </ul>
    </div>
  )
}

function Memory({ history, info }: { history: Totals[]; info: MachineInfo }) {
  const t = history[history.length - 1]
  const lines = [
    { title: 'In use', values: history.map((h) => h.memUsed), max: info.memTotal },
    { title: 'Reserved by apps, including on disk', values: history.map((h) => h.memCommit), max: t.memCommitLimit || 1 },
  ]
  return (
    <section className="card device">
      <h2>{formatMem(info.memTotal)} of memory</h2>
      {lines.map(({ title, values, max }) => (
        <Graph key={title} title={title} now={`${formatMem(values[values.length - 1])} of ${formatMem(max)}`}>
          <Chart className="framed" values={values} max={max} color={RC.mem.color} format={formatMem} label={title} grid />
        </Graph>
      ))}
      <MemoryMap now={t} />
      <DetailList {...memoryDetails(t, info)} />
    </section>
  )
}

interface Line {
  title: string
  resource: Resource
  read: (t: Totals) => number
  max?: number
  format?: (v: number) => string
}

function linesOf(resource: Resource, id: string, now: Totals): Line[] {
  switch (resource) {
    case 'gpu': {
      const of = (t: Totals) => t.gpus.find((g) => g.id === id)
      return [
        { title: 'Usage', resource, read: (t) => of(t)?.usage ?? 0 },
        { title: 'Dedicated memory', resource, read: (t) => of(t)?.memUsed ?? 0, max: of(now)?.memTotal || 1, format: formatMem },
        { title: 'Shared memory', resource, read: (t) => of(t)?.sharedUsed ?? 0, max: of(now)?.sharedTotal || 1, format: formatMem },
      ]
    }
    case 'disk': {
      const of = (t: Totals) => t.disks.find((d) => d.id === id)
      return [
        { title: 'Active time', resource, read: (t) => of(t)?.busy ?? 0, max: 100, format: formatPercent },
        { title: 'Read', resource, read: (t) => of(t)?.read ?? 0 },
        { title: 'Write', resource, read: (t) => of(t)?.write ?? 0 },
      ]
    }
    default: {
      const of = (t: Totals) => t.nets.find((n) => n.id === id)
      return [
        { title: 'Download', resource, read: (t) => of(t)?.down ?? 0 },
        { title: 'Upload', resource, read: (t) => of(t)?.up ?? 0 },
      ]
    }
  }
}

function Engines({ id, history }: { id: string; history: Totals[] }) {
  return (
    <div className="engines">
      {enginesOf(id, history).map(({ name, values }) => (
        <Graph key={name} title={name} now={formatPercent(values[values.length - 1])}>
          <Chart className="framed" values={values} max={100} color={RC.gpu.color} format={formatPercent} label={name} grid />
        </Graph>
      ))}
    </div>
  )
}

function Device({ resource, id, history }: { resource: Resource; id: string; history: Totals[] }) {
  const now = history[history.length - 1]
  const device = devicesOf(resource, now).find((d) => d.id === id)
  if (!device) return null
  const lines = linesOf(resource, id, now)
  const [first, ...rest] = lines.map(({ title, read, max, format = FORMAT[resource] }) => {
    const values = history.map(read)
    return (
      <Graph key={title} title={title} now={format(values[values.length - 1])}>
        <Chart
          className="framed"
          values={values}
          max={max ?? graphMax(resource, values, 0)}
          color={RC[resource].color}
          format={format}
          label={`${device.label} ${title}`}
          grid
        />
      </Graph>
    )
  })
  return (
    <section className="card device">
      <h2>{device.label === device.hardware || resource === 'gpu' ? device.hardware : `${device.label} ${device.hardware}`}</h2>
      {first}
      {resource === 'gpu' && <Engines id={id} history={history} />}
      <div className={resource === 'gpu' ? 'pair' : 'stack'}>{rest}</div>
      <DetailList {...deviceDetails(resource, id, now)} />
    </section>
  )
}

interface Entry {
  key: string
  resource: Resource
  id: string
  title: string
  detail: string
  values: number[]
  max: number
}

function entriesOf(history: Totals[], info: MachineInfo): Entry[] {
  const t = history[history.length - 1]
  const whole = (resource: 'cpu' | 'mem', detail: string): Entry => {
    const values = history.map((h) => totalOf(resource, h))
    return { key: resource, resource, id: '', title: RC[resource].name, detail, values, max: graphMax(resource, values, info.memTotal) }
  }
  const each = (resource: Resource, name: string, title: (id: string, label: string) => string, detail: (id: string) => string) =>
    devicesOf(resource, t).map(({ id, label }): Entry => {
      const [line] = linesOf(resource, id, t)
      const values = resource === 'net' ? deviceSeries(resource, id, history) : history.map(line.read)
      return {
        key: `${resource} ${id}`,
        resource,
        id,
        title: `${name}${title(id, label)}`,
        detail: detail(id),
        values,
        max: line.max ?? graphMax(resource, values, info.memTotal),
      }
    })
  const warm = (temp: number | null | undefined) => (temp == null ? '' : `, ${formatTemp(temp)}`)
  return [
    whole('cpu', `${formatCpu(t.cpu)}, ${t.cpuTemp === null ? formatGhz(t.cpuMhz) : formatTemp(t.cpuTemp)}`),
    whole('mem', `${formatMem(t.memUsed)} of ${formatMem(info.memTotal)}`),
    ...each(
      'disk',
      'Disk ',
      (_, label) => label.replace(/^Disk /, ''),
      (id) => {
        const d = t.disks.find((x) => x.id === id)
        return `${formatPercent(d?.busy ?? 0)}${warm(d?.temp)}`
      },
    ),
    ...each(
      'net',
      '',
      (_, label) => label,
      (id) => {
        const n = t.nets.find((x) => x.id === id)
        return `↓ ${formatNet(n?.down ?? 0)} ↑ ${formatNet(n?.up ?? 0)}`
      },
    ),
    ...each(
      'gpu',
      t.gpus.length > 1 ? 'GPU ' : 'GPU',
      (id) => (t.gpus.length > 1 ? String(t.gpus.findIndex((g) => g.id === id)) : ''),
      (id) => {
        const g = t.gpus.find((x) => x.id === id)
        return `${formatPercent(g?.usage ?? 0)}${warm(g?.temp)}`
      },
    ),
  ]
}

export function Performance() {
  const history = useStore((s) => s.history)
  const info = useStore((s) => s.info)
  const [chosen, setChosen] = useState('cpu')
  if (!info || !history.length) return null
  const entries = entriesOf(history, info)
  const current = entries.find((e) => e.key === chosen) ?? entries[0]
  return (
    <div className="page">
      <div className="page-head">
        <h1>Performance</h1>
      </div>
      <div className="performance">
        <div className="rail" role="group" aria-label="Choose what to show">
          {entries.map((e) => (
            <button key={e.key} type="button" aria-pressed={e === current} onClick={() => setChosen(e.key)}>
              <Chart
                className="framed"
                height={46}
                values={e.values}
                max={e.max}
                color={RC[e.resource].color}
                format={FORMAT[e.resource]}
                label={`${e.title} over the last 2 minutes`}
                still
              />
              <span>
                <b>{e.title}</b>
                <span className="num">{e.detail}</span>
              </span>
            </button>
          ))}
        </div>
        <div className="scroll">
          {current.resource === 'cpu' ? (
            <Cpu history={history} info={info} />
          ) : current.resource === 'mem' ? (
            <Memory history={history} info={info} />
          ) : (
            <Device key={current.key} resource={current.resource} id={current.id} history={history} />
          )}
          <TopApps resource={current.resource} count={5} />
        </div>
      </div>
    </div>
  )
}
