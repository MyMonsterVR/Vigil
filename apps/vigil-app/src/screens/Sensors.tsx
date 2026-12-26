import { useEffect, useState, type CSSProperties } from 'react'
import { getBackend } from '../ipc/backend'
import type { Sensor } from '../ipc/types'
import { formatTemp, formatWatts } from '../lib/format'
import { HEAT, heatOf, SCALE_TOP, zonesOf } from '../lib/heat'
import { RC } from '../lib/resources'
import { useStore } from '../state/store'
import { refreshHelper, showProblem, useUi } from '../state/ui'
import './Sensors.css'

const FORMATS: Record<Sensor['unit'], (v: number) => string> = {
  celsius: formatTemp,
  watts: formatWatts,
  rpm: (v) => `${Math.round(v)} rpm`,
}

function CpuCard() {
  const helper = useUi((s) => s.helper)
  const [busy, setBusy] = useState(false)
  const sensor = helper?.status?.cpuSensor

  const change = async (on: boolean) => {
    setBusy(true)
    try {
      await (await getBackend()).cpuTemperature(on)
      await refreshHelper()
    } catch (error) {
      showProblem(error)
    } finally {
      setBusy(false)
    }
  }

  const text = !helper?.connected
    ? 'Needs the admin helper. Turn it on at the bottom left.'
    : sensor === 'on'
      ? 'On. Read through the PawnIO driver.'
      : sensor === 'driverMissing'
        ? 'Needs PawnIO, a free driver. Install it, then turn this on.'
        : sensor === 'unsupported'
          ? 'Vigil can’t read the temperature of this processor.'
          : 'Off. Windows can’t read this on its own, so Vigil uses PawnIO, a separate driver.'

  return (
    <section className="card">
      <div className="setting">
        <div>
          <b>CPU temperature and power</b>
          <span>{text}</span>
        </div>
        {sensor === 'driverMissing' && (
          <button type="button" className="btn" onClick={() => void getBackend().then((b) => b.openLink('pawnio')).catch(showProblem)}>
            Get PawnIO
          </button>
        )}
        {helper?.connected && sensor !== 'unsupported' && (
          <button type="button" className={sensor === 'on' ? 'btn' : 'btn primary'} disabled={busy} onClick={() => void change(sensor !== 'on')}>
            {sensor === 'on' ? 'Turn off' : 'Turn on'}
          </button>
        )}
      </div>
    </section>
  )
}

function Row({ sensor }: { sensor: Sensor }) {
  const format = FORMATS[sensor.unit]
  const heat = sensor.unit === 'celsius' ? heatOf(sensor, sensor.now) : null
  const full = heat ? SCALE_TOP : sensor.high || 1
  return (
    <div className="sensor" style={{ '--tone': heat?.color ?? 'var(--part)' } as CSSProperties}>
      <div className="sensor-line">
        <span>{sensor.name}</span>
        {heat && <em>{heat.name}</em>}
        <b className="num">{format(sensor.now)}</b>
      </div>
      <div className="gauge" aria-hidden="true">
        {heat && (
          <span>
            {zonesOf(sensor).map((z) => (
              <span key={z.color} style={{ width: `${z.width}%`, background: z.color }} />
            ))}
          </span>
        )}
        <i style={{ width: `${Math.min(100, (sensor.now / full) * 100)}%` }} />
      </div>
      <div className="sensor-range">
        <span>
          Lowest <span className="num">{format(sensor.low)}</span>
        </span>
        <span>
          Highest <span className="num">{format(sensor.high)}</span>
        </span>
      </div>
    </div>
  )
}

export function Sensors() {
  const tick = useStore((s) => s.history[s.history.length - 1]?.timeMs)
  const [sensors, setSensors] = useState<Sensor[] | null>(null)

  useEffect(() => {
    let current = true
    getBackend()
      .then((b) => b.sensors())
      .then((next) => current && setSensors(next))
      .catch(console.error)
    return () => {
      current = false
    }
  }, [tick])

  const groups = [...new Set(sensors?.map((s) => s.group))]
  return (
    <div className="page">
      <div className="page-head">
        <h1>Sensors</h1>
      </div>
      <div className="scroll">
        <CpuCard />
        {sensors?.length === 0 && <p className="mu">No sensor on this PC answers without the admin helper.</p>}
        <div className="sensor-cards">
          {groups.map((group) => {
            const inside = sensors?.filter((s) => s.group === group) ?? []
            const { part } = inside[0]
            return (
              <section key={group} className="card sensor-card" style={{ '--part': RC[part].color } as CSSProperties}>
                <h2>
                  <span>{RC[part].name}</span>
                  {group}
                </h2>
                {inside.map((s) => (
                  <Row key={s.name} sensor={s} />
                ))}
              </section>
            )
          })}
        </div>
        {groups.length > 0 && (
          <div className="heat-key">
            {HEAT.map((h) => (
              <span key={h.name}>
                <i style={{ background: h.color }} />
                {h.name}
              </span>
            ))}
            <span>General guide, your hardware’s own limits can differ. Lowest and highest are since Vigil started.</span>
          </div>
        )}
      </div>
    </div>
  )
}
