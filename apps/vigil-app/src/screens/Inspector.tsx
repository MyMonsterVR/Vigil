import { useEffect, useState } from 'react'
import { AppIcon } from '../components/AppIcon'
import { Chart } from '../components/Chart'
import { Icon } from '../components/Icon'
import { getBackend } from '../ipc/backend'
import type { Signature, VirusCheck } from '../ipc/types'
import { explain } from '../lib/explain'
import { formatCount, formatCpu, formatMem, formatStarted } from '../lib/format'
import { problemText } from '../lib/problem'
import { RC } from '../lib/resources'
import type { Subject } from '../lib/subject'
import { useStore } from '../state/store'
import { addRuleFor, forceQuit, restart, setSuspended, showProblem } from '../state/ui'
import { useCpuHistory } from '../state/useCpuHistory'

const SIGNED: Record<Exclude<Signature['state'], 'valid'>, string> = {
  broken: 'Signature is broken, the file was changed',
  missing: 'Not signed, so its maker is unproven',
  unknown: 'Signature unknown',
}

function verdictText(check: VirusCheck) {
  if (check.how === 'noKey') return 'VirusTotal opened in your browser'
  if (check.verdict.state === 'unknown') return 'VirusTotal has never seen this file'
  return `VirusTotal: ${check.verdict.flagged} of ${check.verdict.total} flagged it`
}

function Trust({ id, path }: { id: string; path: string }) {
  const [signature, setSignature] = useState<Signature | null>(null)
  const [check, setCheck] = useState<VirusCheck | 'busy' | string | null>(null)

  useEffect(() => {
    let current = true
    getBackend()
      .then((b) => b.signatureOf(id))
      .then((found) => current && setSignature(found))
      .catch(() => current && setSignature({ state: 'unknown' }))
    return () => {
      current = false
    }
  }, [id])

  const run = async () => {
    setCheck('busy')
    try {
      const backend = await getBackend()
      const result = await backend.virusCheck(id)
      if (result.how === 'noKey') await backend.openLink(result.hash)
      setCheck(result)
    } catch (error) {
      setCheck(problemText(error))
    }
  }

  const done = check !== null && typeof check === 'object' ? check : null
  const flagged = done?.how === 'verdict' && done.verdict.state === 'known' && done.verdict.flagged > 0
  const bad = flagged || (signature !== null && signature.state !== 'valid')
  const hash = done?.how === 'verdict' ? done.verdict.hash : null
  return (
    <div className={`trust${bad ? ' bad' : ''}`} title={path}>
      <Icon name="shield" size={18} />
      <div>
        <div>{!signature ? 'Checking signature…' : signature.state === 'valid' ? `Signed by ${signature.by}` : SIGNED[signature.state]}</div>
        {done && <div className={flagged ? 'flagged' : undefined}>{verdictText(done)}</div>}
        {typeof check === 'string' && check !== 'busy' && <div>{check}</div>}
        {hash ? (
          <button type="button" className="link" onClick={() => void getBackend().then((b) => b.openLink(hash)).catch(showProblem)}>
            See the report
          </button>
        ) : (
          <button
            type="button"
            className="link"
            disabled={check === 'busy'}
            title="Sends only the file’s fingerprint, never the file"
            onClick={() => void run()}
          >
            {check === 'busy' ? 'Checking…' : 'Check with VirusTotal'}
          </button>
        )}
      </div>
    </div>
  )
}

function Actions({ subject }: { subject: Subject }) {
  const locked = subject.kind === 'protected' || subject.kind === 'critical'
  return (
    <div className="actions">
      <button type="button" className="btn danger" onClick={() => void forceQuit(subject)}>
        {subject.kind === 'system' ? 'Force quit as admin' : 'Force quit'}
      </button>
      <button type="button" className="btn" disabled={locked} onClick={() => void setSuspended(subject, !subject.suspended)}>
        {subject.suspended ? 'Resume' : 'Suspend'}
      </button>
      <button type="button" className="btn" disabled={locked} onClick={() => void restart(subject)}>
        Restart
      </button>
      <button type="button" className="btn" disabled={locked} onClick={() => addRuleFor(subject)}>
        Add rule
      </button>
    </div>
  )
}

export function Inspector() {
  const subject = useStore((s) => s.subject)
  const closed = useStore((s) => s.closed)
  const now = useStore((s) => s.history[s.history.length - 1]?.timeMs ?? 0)
  const values = useCpuHistory()
  if (!subject) return <aside className="inspector" aria-label="Details" />

  const facts: [string, string | number, string?][] = [
    ['Runs as', subject.user ?? 'Another account'],
    ['PID', subject.pid, 'num'],
    ['Made by', subject.company ?? 'Unknown'],
    ['Memory', formatMem(subject.mem), 'num'],
    ['Threads', formatCount(subject.threads), 'num'],
    ['Started', formatStarted(subject.startedMs, now), 'num'],
  ]
  const { id } = subject

  return (
    <aside className="inspector" aria-label="Details">
      <div>
        <div className="subject-head">
          <AppIcon path={subject.path} size={28} />
          <h2>{subject.name}</h2>
        </div>
        {closed ? (
          <p className="note">This process has closed</p>
        ) : subject.hung ? (
          <p className="note warn">⚠ Not responding</p>
        ) : (
          subject.suspended && <p className="note">Suspended</p>
        )}
      </div>
      <p className="about">{explain(subject)}</p>
      <dl>
        {facts.map(([label, value, className]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd className={className}>{value}</dd>
          </div>
        ))}
        <div className="wide">
          <dt>
            Location
            {subject.path && !closed && (
              <button type="button" className="link" onClick={() => void getBackend().then((b) => b.showFile(id)).catch(showProblem)}>
                Show file
              </button>
            )}
          </dt>
          <dd>{subject.path ?? 'Unknown'}</dd>
        </div>
      </dl>
      {subject.path && !closed && <Trust key={id} id={id} path={subject.path} />}
      <div>
        <div className="graph-head">
          <span>CPU, last 2 minutes</span>
          <span className="num">{closed ? '' : formatCpu(subject.cpu)}</span>
        </div>
        <Chart
          className="inspector-chart"
          values={values}
          max={values.reduce((a, b) => Math.max(a, b), 4) * 1.15}
          color={RC.cpu.color}
          format={formatCpu}
          label={`${subject.name} CPU over the last 2 minutes`}
          grid
        />
      </div>
      {!closed && <Actions subject={subject} />}
    </aside>
  )
}
