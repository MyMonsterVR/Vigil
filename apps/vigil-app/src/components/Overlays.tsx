import { useEffect, useState } from 'react'
import { getBackend } from '../ipc/backend'
import type { QuitProgress, QuitStep, QuitUpdate, Refusal } from '../ipc/types'
import { formatMem } from '../lib/format'
import { topGroups } from '../lib/groups'
import { groupKey } from '../lib/order'
import { problemText } from '../lib/problem'
import { findSubject } from '../lib/subject'
import { useStore } from '../state/store'
import {
  cancelQuit,
  closeFreeMemory,
  closeQuit,
  dismissToast,
  forceQuit,
  installHelper,
  openAgain,
  showProblem,
  toast,
  useUi,
  type QuitJob,
} from '../state/ui'
import { Dialog } from './Dialog'

const STEPS: Record<QuitStep, [string, string]> = {
  ask: ['Asking it to close', 'Asked it to close'],
  end: ['Ending it as you', 'Tried to end it as you'],
  admin: ['Ending it as administrator', 'Tried to end it as administrator'],
}

const PROGRESS: Record<QuitProgress, string> = {
  working: '…',
  done: 'Closed',
  noAnswer: 'No answer',
  denied: 'Access denied',
  failed: 'Did not work',
  noHelper: 'The admin helper is not running',
}

function Step({ step, progress }: QuitUpdate) {
  const working = progress === 'working'
  const done = progress === 'done'
  return (
    <li>
      <i className={working ? undefined : done ? 'good' : 'bad'} aria-hidden="true">
        {working ? '·' : done ? '✓' : '×'}
      </i>
      <span>
        <b>{STEPS[step][working ? 0 : 1]}</b> <span className="mu">{PROGRESS[progress]}</span>
      </span>
    </li>
  )
}

function refusalOf(why: Refusal, name: string): [string, string] {
  switch (why.reason) {
    case 'critical':
      return [
        'Quitting this will crash Windows',
        `Windows marks ${name} as critical. Ending it stops the whole PC, and you lose unsaved work.`,
      ]
    case 'protected':
      return [
        'This one can’t be force quit',
        `Windows protects ${name}. Even an administrator can’t end it, so there is no way to force it from here.`,
      ]
    case 'own':
      return ['This is part of Vigil', 'To close Vigil, right-click its icon by the clock and choose Quit Vigil.']
    default:
      return [`Could not close ${name}`, problemText(why)]
  }
}

function QuitDialog({ job }: { job: QuitJob }) {
  const { name } = job.target
  const { outcome, steps } = job
  const installing = useUi((s) => s.installing)
  const list = steps.length > 0 && (
    <ul className="steps" aria-live="polite">
      {steps.map((s) => (
        <Step key={s.step} {...s} />
      ))}
    </ul>
  )

  if (outcome?.result === 'closed') {
    const { again } = outcome
    return (
      <Dialog title={`${name} closed`} onClose={closeQuit}>
        {list}
        <div className="dialog-actions">
          <button type="button" className="btn primary" autoFocus onClick={closeQuit}>
            Done
          </button>
          {again && (
            <button
              type="button"
              className="btn"
              onClick={() => {
                closeQuit()
                void openAgain(again, name)
              }}
            >
              Start it again
            </button>
          )}
        </div>
      </Dialog>
    )
  }

  if (outcome?.result === 'refused') {
    const [title, text] = refusalOf(outcome.why, name)
    return (
      <Dialog title={title} onClose={closeQuit}>
        <p>{text}</p>
        {list}
        <div className="dialog-actions">
          <button type="button" className="btn primary" autoFocus onClick={closeQuit}>
            {outcome.why.reason === 'critical' ? 'Keep it running' : 'Close'}
          </button>
        </div>
      </Dialog>
    )
  }

  if (outcome?.result === 'needsHelper') {
    const again = async () => {
      await installHelper()
      if (!useUi.getState().helper?.connected) return
      closeQuit()
      void forceQuit(job.target, job.restart)
    }
    return (
      <Dialog title={`${name} needs admin rights to close`} onClose={closeQuit}>
        {list}
        <p>The admin helper can close it. Windows asks you once when you set it up, and never again after that.</p>
        <div className="dialog-actions">
          <button type="button" className="btn primary" autoFocus disabled={installing} onClick={() => void again()}>
            {installing ? 'Setting up…' : 'Set up and close it'}
          </button>
          <button type="button" className="btn" onClick={closeQuit}>
            Cancel
          </button>
        </div>
      </Dialog>
    )
  }

  return (
    <Dialog title={`Closing ${name}`} onClose={() => void cancelQuit()}>
      {list}
      {steps.some((s) => s.step === 'ask' && s.progress === 'working') && (
        <p>If it doesn’t answer in a few seconds, Vigil ends it and unsaved work in it is lost.</p>
      )}
      <div className="dialog-actions">
        <button type="button" className="btn" autoFocus onClick={() => void cancelQuit()}>
          Cancel
        </button>
      </div>
    </Dialog>
  )
}

function FreeMemory() {
  const now = useStore((s) => s.history[s.history.length - 1])
  const info = useStore((s) => s.info)
  const groups = useStore((s) => s.groups)
  const helper = useStore((s) => s.helper)
  const [busy, setBusy] = useState(false)
  if (!now || !info || !groups) return null
  const linux = groups.find((g) => /^vmmem(wsl)?$/i.test(g.root.exe))
  const apps = topGroups(
    groups.filter((g) => g.kind === 'user' && g.hasWindow && !/^(explorer|vigil)\.exe$/i.test(g.root.exe)),
    'mem',
    3,
  )

  const run = async (work: () => Promise<void>, done: string) => {
    setBusy(true)
    try {
      await work()
      toast(done)
      closeFreeMemory()
    } catch (error) {
      showProblem(error)
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog title="Free up memory" onClose={closeFreeMemory}>
      <p>
        {formatMem(now.memUsed)} of {formatMem(info.memTotal)} is in use. Closing an app you don’t need gives back the most.
      </p>
      <div>
        {linux && (
          <div className="setting">
            <div>
              <b>Shut down Linux</b>
              <span>Uses {formatMem(linux.mem)}. Stops Docker and everything else running in WSL</span>
            </div>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => void run(async () => (await getBackend()).stopLinux(), 'Linux is shut down')}
            >
              Shut down
            </button>
          </div>
        )}
        {apps.map((g) => (
          <div className="setting" key={g.id}>
            <div>
              <b>{g.name}</b>
              <span>Uses {formatMem(g.mem)}</span>
            </div>
            <button
              type="button"
              className="btn"
              onClick={() => {
                const subject = findSubject(groupKey(g.id), groups)
                closeFreeMemory()
                if (subject) void forceQuit(subject)
              }}
            >
              Quit
            </button>
          </div>
        ))}
        <div className="setting">
          <div>
            <b>Clear cache</b>
            <span>
              {formatMem(now.memCached)}. Windows refills it, so this only helps if a game stutters
              {!helper && '. Needs the admin helper'}
            </span>
          </div>
          <button
            type="button"
            className="btn"
            disabled={busy || !helper}
            onClick={() => void run(async () => (await getBackend()).clearCache(), 'Cache cleared')}
          >
            Clear
          </button>
        </div>
      </div>
      <div className="dialog-actions">
        <button type="button" className="btn primary" autoFocus onClick={closeFreeMemory}>
          Close
        </button>
      </div>
    </Dialog>
  )
}

function Toast() {
  const current = useUi((s) => s.toast)
  const id = current?.id
  useEffect(() => {
    if (id === undefined) return
    const timer = setTimeout(() => dismissToast(id), 6000)
    return () => clearTimeout(timer)
  }, [id])
  return (
    <div role="status">
      {current && (
        <div className="toast">
          <span>{current.text}</span>
          {current.action && (
            <button
              type="button"
              onClick={() => {
                dismissToast(current.id)
                current.action?.run()
              }}
            >
              {current.action.label}
            </button>
          )}
        </div>
      )}
    </div>
  )
}

export function Overlays() {
  const quit = useUi((s) => s.quit)
  const freeing = useUi((s) => s.freeing)
  return (
    <>
      {quit?.visible && <QuitDialog job={quit} />}
      {freeing && <FreeMemory />}
      <Toast />
    </>
  )
}
