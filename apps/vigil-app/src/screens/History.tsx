import { memo, useEffect, useMemo, useRef, useState, type PointerEvent } from 'react'
import { Segments } from '../components/Controls'
import { Icon } from '../components/Icon'
import { getBackend } from '../ipc/backend'
import type { HistoryRange, Lane, Moment } from '../ipc/types'
import { FORMAT, formatClock, formatDay } from '../lib/format'
import { headline, laneLook, lanePath, TEMPERATURES, type AppMetric } from '../lib/lanes'
import { RC } from '../lib/resources'
import { useStore } from '../state/store'
import { showProblem } from '../state/ui'
import './History.css'

const HOUR = 3600e3
const POINTS = 360
const SPANS = { '1': '1 hour', '6': '6 hours', '24': '24 hours', '168': '7 days' } as const
type Span = keyof typeof SPANS

const SPAN_OPTIONS = Object.entries(SPANS) as [Span, string][]
const METRIC_OPTIONS = (['cpu', 'gpu', 'mem', 'disk', 'net'] as const).map((r) => [r, RC[r].name] as const)

const LaneRow = memo(function LaneRow({ lane, memTotal, at, onPoint }: { lane: Lane; memTotal: number; at: number; onPoint: (at: number) => void }) {
  const look = useMemo(() => laneLook(lane, memTotal), [lane, memTotal])
  const path = useMemo(() => lanePath(lane.values, look.max), [lane, look.max])
  const last = lane.values.length - 1
  const value = lane.values[Math.round(at * last)]

  const move = (event: PointerEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect()
    onPoint(Math.max(0, Math.min(1, (event.clientX - box.left) / box.width)))
  }

  return (
    <div className="lane">
      <div>
        <span className="lane-name" title={lane.device ?? undefined}>
          {look.name} {look.device}
        </span>
        <b className="num">{value == null ? '–' : look.format(value)}</b>
      </div>
      <div className="lane-graph" onPointerMove={move}>
        <svg viewBox={`0 0 ${last} 100`} preserveAspectRatio="none" role="img" aria-label={`${look.name} ${look.device ?? ''}`}>
          <path className="chart-grid" d={`M0 25H${last}M0 50H${last}M0 75H${last}`} />
          <path className="chart-line" d={path} stroke={look.color} />
        </svg>
        <i style={{ left: `${at * 100}%` }} />
      </div>
    </div>
  )
})

function Who({ time }: { time: number }) {
  const [metric, setMetric] = useState<AppMetric>('cpu')
  const [moment, setMoment] = useState<Moment | null | undefined>(undefined)
  const wanted = useRef(0)

  useEffect(() => {
    wanted.current = time
    const timer = setTimeout(() => {
      getBackend()
        .then((b) => b.historyAt(Math.round(time)))
        .then((found) => wanted.current === time && setMoment(found))
        .catch(console.error)
    }, 60)
    return () => clearTimeout(timer)
  }, [time])

  const apps = [...(moment?.apps ?? [])]
    .filter((a) => (a[metric] ?? 0) > 0)
    .sort((a, b) => (b[metric] ?? 0) - (a[metric] ?? 0))
    .slice(0, 8)
  const top = apps[0]?.[metric] || 1

  return (
    <section className="card who">
      <div>
        <h2>{moment === undefined ? 'Reading…' : moment ? headline(moment.apps, metric) : 'Vigil was not recording then'}</h2>
        <p className="mu num">
          {formatDay(time)} {formatClock(time, true)}
        </p>
      </div>
      <Segments label="Sort apps by" options={METRIC_OPTIONS} value={metric} onChange={setMetric} />
      {metric === 'net' && moment && moment.apps.every((a) => a.net === null) && (
        <p className="mu">Network per app is recorded while the admin helper runs.</p>
      )}
      {apps.map((a) => (
        <div key={a.name} className="who-app">
          <span>{a.name}</span>
          <span className="num">{FORMAT[metric](a[metric] ?? 0)}</span>
          <i style={{ width: `${((a[metric] ?? 0) / top) * 100}%`, background: RC[metric].color }} />
        </div>
      ))}
    </section>
  )
}

export function History() {
  const memTotal = useStore((s) => s.info?.memTotal ?? 0)
  const [span, setSpan] = useState<Span>('1')
  const [end, setEnd] = useState<number | null>(null)
  const [range, setRange] = useState<HistoryRange | null | undefined>(undefined)
  const [at, setAt] = useState(1)
  const [temperatures, setTemperatures] = useState(false)
  const length = Number(span) * HOUR

  useEffect(() => {
    let current = true
    const load = async () => {
      const to = end ?? Date.now()
      const next = await (await getBackend()).historyRange(to - length, to, POINTS)
      if (current) setRange(next)
    }
    load().catch(showProblem)
    const timer = end === null ? setInterval(() => load().catch(console.error), 10_000) : undefined
    return () => {
      current = false
      clearInterval(timer)
    }
  }, [length, end])

  const title = range && `${formatDay(range.from)} ${formatClock(range.from)} to ${formatDay(range.to)} ${formatClock(range.to)}`
  const older = !!range?.oldest && range.oldest < range.from
  const go = (direction: 1 | -1) => {
    const to = (range?.to ?? Date.now()) + direction * length
    setEnd(to >= Date.now() - 1000 ? null : to)
  }
  const lanes = range?.lanes.filter((l) => temperatures || !TEMPERATURES.has(l.kind)) ?? []

  return (
    <div className="page">
      <div className="page-head">
        <h1>History</h1>
        <button type="button" className="btn" aria-pressed={temperatures} onClick={() => setTemperatures(!temperatures)}>
          {temperatures ? 'Hide temperatures' : 'Show temperatures'}
        </button>
        <Segments
          label="How far to look"
          options={SPAN_OPTIONS}
          value={span}
          onChange={(next) => {
            setSpan(next)
            setEnd(null)
            setAt(1)
          }}
        />
      </div>
      {range === null && <p className="mu">Vigil could not open its history file.</p>}
      {range && !range.oldest && <p className="mu">Nothing recorded yet. Vigil starts filling this in while it runs.</p>}
      {range && range.oldest && (
        <>
          <div className="when">
            <button type="button" className="icon-button" aria-label="Earlier" disabled={!older} onClick={() => go(-1)}>
              <Icon name="back" />
            </button>
            <button type="button" className="icon-button" aria-label="Later" disabled={end === null} onClick={() => go(1)}>
              <Icon name="chevron" />
            </button>
            <span className="num">{title}</span>
          </div>
          <div className="history">
            <div className="card lanes">
              <div className="lanes-scroll">
                {lanes.map((lane) => (
                  <LaneRow key={lane.id} lane={lane} memTotal={memTotal} at={at} onPoint={setAt} />
                ))}
                {!lanes.length && <p className="mu">Nothing recorded in this time.</p>}
              </div>
              <div className="lane time">
                <span className="mu">Time</span>
                <div>
                  <input
                    type="range"
                    min={0}
                    max={POINTS - 1}
                    value={Math.round(at * (POINTS - 1))}
                    aria-label="Time"
                    aria-valuetext={formatClock(range.from + at * length)}
                    onChange={(e) => setAt(e.target.valueAsNumber / (POINTS - 1))}
                  />
                  <div className="ticks num">
                    {[0, 0.25, 0.5, 0.75, 1].map((x) => {
                      const time = range.from + x * (range.to - range.from)
                      return <span key={x}>{length > 24 * HOUR ? formatDay(time) : formatClock(time)}</span>
                    })}
                  </div>
                </div>
              </div>
            </div>
            <Who time={range.from + at * (range.to - range.from)} />
          </div>
        </>
      )}
    </div>
  )
}
