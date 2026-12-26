import { useEffect, useMemo, useState, type FormEvent } from 'react'
import { Segments, Switch } from '../components/Controls'
import { Icon } from '../components/Icon'
import type { Metric, Rule, RuleKind, RuleView, When } from '../ipc/types'
import { describe, devicesFor, METRICS } from '../lib/rules'
import { useStore } from '../state/store'
import { loadRules, saveRules, showProblem, toast, useUi } from '../state/ui'
import './Rules.css'

const REFRESH_MS = 3000

export function useRules() {
  const rules = useUi((s) => s.rules)
  useEffect(() => {
    loadRules().catch(showProblem)
    const timer = setInterval(() => loadRules().catch(console.error), REFRESH_MS)
    return () => clearInterval(timer)
  }, [])
  return rules
}

const current = () => useUi.getState().rules?.map((v) => v.rule) ?? []

export function RuleRow({ view: { rule, state }, removable }: { view: RuleView; removable?: boolean }) {
  const totals = useStore((s) => s.history[s.history.length - 1])
  const [title, detail] = describe(rule, totals)
  return (
    <div className="setting">
      <div>
        <b>{title}</b>
        <span>
          {detail}
          {rule.on && state.active && <em> {rule.type === 'cap' ? 'Limiting now' : 'High now'}</em>}
        </span>
        {rule.on && state.problem && <span className="warn">{state.problem}</span>}
      </div>
      {removable && (
        <button
          type="button"
          className="icon-button"
          aria-label={`Delete ${title}`}
          title="Delete"
          onClick={() => void saveRules(current().filter((r) => r.id !== rule.id))}
        >
          <Icon name="trash" />
        </button>
      )}
      <Switch
        on={rule.on}
        label={title}
        onChange={(on) => void saveRules(current().map((r) => (r.id === rule.id ? { ...r, on } : r)))}
      />
    </div>
  )
}

function useApps() {
  const groups = useStore((s) => s.groups)
  const preset = useUi((s) => s.ruleFor)
  return useMemo(() => {
    const apps = new Map<string, string>()
    if (preset) apps.set(preset.exe.toLowerCase(), preset.name)
    for (const g of groups ?? []) {
      const exe = g.root.exe.toLowerCase()
      if (g.kind === 'user' && exe !== 'vigil-app.exe' && !apps.has(exe)) apps.set(exe, g.name)
    }
    return [...apps].sort((a, b) => a[1].localeCompare(b[1]))
  }, [groups, preset])
}

function AppSelect({ label, value, apps, onChange }: { label: string; value: string; apps: [string, string][]; onChange: (exe: string) => void }) {
  return (
    <label>
      {label}
      <select className="field" value={value} onChange={(e) => onChange(e.target.value)}>
        {apps.map(([exe, name]) => (
          <option key={exe} value={exe}>
            {name}
          </option>
        ))}
      </select>
    </label>
  )
}

function useAdd() {
  return async (kind: RuleKind) => {
    const rule: Rule = { id: crypto.randomUUID(), on: true, ...kind }
    if (await saveRules([...current(), rule])) toast('Rule added')
  }
}

function CapForm() {
  const apps = useApps()
  const add = useAdd()
  const [app, setApp] = useState(() => useUi.getState().ruleFor?.exe.toLowerCase() ?? '')
  const [percent, setPercent] = useState(10)
  const [when, setWhen] = useState<When['type']>('always')
  const [other, setOther] = useState('')
  const exe = app || apps[0]?.[0]
  const while_ = other || apps[0]?.[0]
  const nameOf = (id: string) => apps.find(([e]) => e === id)?.[1] ?? id

  useEffect(() => () => useUi.setState({ ruleFor: null }), [])

  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (!exe) return
    void add({
      type: 'cap',
      exe,
      name: nameOf(exe),
      percent,
      when: when === 'running' ? { type: when, exe: while_, name: nameOf(while_) } : { type: when },
    })
  }

  return (
    <form className="rule-form" onSubmit={submit}>
      <AppSelect label="App" value={exe} apps={apps} onChange={setApp} />
      <label>
        <span>
          Use at most <b className="num">{percent}%</b> CPU
        </span>
        <input type="range" min={1} max={90} value={percent} onChange={(e) => setPercent(e.target.valueAsNumber)} />
      </label>
      <label>
        When
        <select className="field" value={when} onChange={(e) => setWhen(e.target.value as When['type'])}>
          <option value="always">Always</option>
          <option value="fullScreen">While a full-screen app is open</option>
          <option value="running">While another app runs</option>
        </select>
      </label>
      {when === 'running' && <AppSelect label="Other app" value={while_} apps={apps} onChange={setOther} />}
      <button type="submit" className="btn primary" disabled={!exe}>
        Add rule
      </button>
    </form>
  )
}

function AlertForm() {
  const totals = useStore((s) => s.history[s.history.length - 1])
  const add = useAdd()
  const [metric, setMetric] = useState<Metric>('gpuTemp')
  const [device, setDevice] = useState('')
  const [above, setAbove] = useState(METRICS.gpuTemp.start)
  const [seconds, setSeconds] = useState(10)
  const { unit, max, per } = METRICS[metric]
  const devices = devicesFor(metric, totals)

  const submit = (event: FormEvent) => {
    event.preventDefault()
    void add({ type: 'alert', metric, device: device || null, above, seconds })
  }

  return (
    <form className="rule-form" onSubmit={submit}>
      <label>
        Warn me about
        <select
          className="field"
          value={metric}
          onChange={(e) => {
            const next = e.target.value as Metric
            setMetric(next)
            setDevice('')
            setAbove(METRICS[next].start)
          }}
        >
          {Object.entries(METRICS).map(([key, m]) => (
            <option key={key} value={key}>
              {m.name}
            </option>
          ))}
        </select>
      </label>
      {devices.length > 1 && (
        <label>
          {per === 'gpu' ? 'GPU' : 'Disk'}
          <select className="field" value={device} onChange={(e) => setDevice(e.target.value)}>
            <option value="">Any</option>
            {devices.map(([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
        </label>
      )}
      <label>
        <span>
          Above{' '}
          <b className="num">
            {above}
            {unit}
          </b>
        </span>
        <input type="range" min={30} max={max} value={above} onChange={(e) => setAbove(e.target.valueAsNumber)} />
      </label>
      <label>
        For at least
        <select className="field" value={seconds} onChange={(e) => setSeconds(Number(e.target.value))}>
          {[5, 10, 30, 60, 300].map((s) => (
            <option key={s} value={s}>
              {s < 60 ? `${s} seconds` : s === 60 ? '1 minute' : `${s / 60} minutes`}
            </option>
          ))}
        </select>
      </label>
      <button type="submit" className="btn primary">
        Add rule
      </button>
      {metric === 'cpuTemp' && totals?.cpuTemp === null && <p className="mu">This starts working when you turn on CPU temperature in Sensors.</p>}
    </form>
  )
}

function LeakForm({ exists }: { exists: boolean }) {
  const add = useAdd()
  return (
    <form
      className="rule-form"
      onSubmit={(event) => {
        event.preventDefault()
        void add({ type: 'leak' })
      }}
    >
      <p className="mu">Warns you when an app keeps using more and more memory without giving any back.</p>
      <button type="submit" className="btn primary" disabled={exists}>
        {exists ? 'Already added' : 'Add rule'}
      </button>
    </form>
  )
}

type Kind = Rule['type']

const KINDS: [Kind, string][] = [
  ['cap', 'Limit an app'],
  ['alert', 'Warn me'],
  ['leak', 'Watch for leaks'],
]

export function Rules() {
  const rules = useRules()
  const [kind, setKind] = useState<Kind>('cap')
  return (
    <div className="page">
      <div className="page-head">
        <h1>Rules</h1>
      </div>
      <div className="scroll">
        <section className="card">
          {rules?.length === 0 && <p className="mu">No rules yet. Add one below.</p>}
          {rules?.map((view) => <RuleRow key={view.rule.id} view={view} removable />)}
        </section>
        <section className="card new-rule">
          <div className="hero-head">
            <h2>New rule</h2>
            <Segments label="Kind of rule" options={KINDS} value={kind} onChange={setKind} />
          </div>
          {kind === 'cap' && <CapForm />}
          {kind === 'alert' && <AlertForm />}
          {kind === 'leak' && <LeakForm exists={rules?.some((v) => v.rule.type === 'leak') ?? false} />}
        </section>
        <p className="mu">Rules work while Vigil is running, also when its window is closed.</p>
      </div>
    </div>
  )
}
