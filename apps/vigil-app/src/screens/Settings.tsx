import { useEffect, useState, type FormEvent, type ReactNode } from 'react'
import { Switch } from '../components/Controls'
import { getBackend } from '../ipc/backend'
import type { SettingChange, Settings } from '../ipc/types'
import { useStore } from '../state/store'
import { refreshHelper, showProblem, toast, useUi } from '../state/ui'

function Row({ title, text, children }: { title: string; text: string; children: ReactNode }) {
  return (
    <div className="setting">
      <div>
        <b>{title}</b>
        <span>{text}</span>
      </div>
      {children}
    </div>
  )
}

function KeyForm({ saved, change }: { saved: boolean; change: (c: SettingChange) => Promise<boolean> }) {
  const [key, setKey] = useState('')
  const save = async (event: FormEvent) => {
    event.preventDefault()
    if (await change({ what: 'virusTotalKey', value: key })) {
      setKey('')
      toast('Key saved')
    }
  }
  if (saved) {
    return (
      <button type="button" className="btn" onClick={() => void change({ what: 'virusTotalKey', value: '' })}>
        Remove key
      </button>
    )
  }
  return (
    <form className="key-form" onSubmit={(e) => void save(e)}>
      <input
        type="password"
        className="field"
        value={key}
        placeholder="Your key"
        aria-label="VirusTotal key"
        autoComplete="off"
        onChange={(e) => setKey(e.target.value)}
      />
      <button type="submit" className="btn" disabled={!key.trim()}>
        Save
      </button>
      <button type="button" className="link" onClick={() => void getBackend().then((b) => b.openLink('virustotal-key')).catch(showProblem)}>
        Get a key
      </button>
    </form>
  )
}

export function SettingsScreen() {
  const [settings, setSettings] = useState<Settings | null>(null)
  const [clearing, setClearing] = useState(false)
  const helper = useUi((s) => s.helper)
  const connected = useStore((s) => s.helper)
  const replaces = helper?.status?.replacesTaskManager ?? false

  useEffect(() => {
    getBackend()
      .then((b) => b.settings())
      .then(setSettings)
      .catch(showProblem)
  }, [])

  const change = async (next: SettingChange) => {
    try {
      setSettings(await (await getBackend()).changeSetting(next))
      return true
    } catch (error) {
      showProblem(error)
      return false
    }
  }

  const replace = async (on: boolean) => {
    try {
      await (await getBackend()).replaceTaskManager(on)
      await refreshHelper()
    } catch (error) {
      showProblem(error)
    }
  }

  const clear = async () => {
    try {
      await (await getBackend()).clearHistory()
      toast('History deleted')
    } catch (error) {
      showProblem(error)
    }
    setClearing(false)
  }

  if (!settings) return <div className="page" />
  const flag = (what: 'keepRunning' | 'startWithWindows' | 'history', label: string) => (
    <Switch on={settings[what]} label={label} onChange={(value) => void change({ what, value })} />
  )
  return (
    <div className="page">
      <div className="page-head">
        <h1>Settings</h1>
      </div>
      <div className="scroll">
        <section className="card">
          <h2>Opening Vigil</h2>
          <Row
            title="Open Vigil instead of Task Manager"
            text={
              connected || helper?.connected
                ? 'Ctrl+Shift+Esc, Ctrl+Alt+Del and the taskbar menu open Vigil. If Vigil can’t start, Task Manager opens'
                : 'Needs the admin helper'
            }
          >
            <Switch on={replaces} label="Open Vigil instead of Task Manager" disabled={!helper?.connected} onChange={(on) => void replace(on)} />
          </Row>
          <Row title="Start with Windows" text="Starts hidden by the clock, so history and rules always work">
            {flag('startWithWindows', 'Start with Windows')}
          </Row>
          <Row title="Keep running when I close the window" text="Vigil stays by the clock and opens at once">
            {flag('keepRunning', 'Keep running when I close the window')}
          </Row>
          <Row title="Windows Task Manager" text="The original is still there">
            <button type="button" className="btn" onClick={() => void getBackend().then((b) => b.openTaskManager()).catch(showProblem)}>
              Open it
            </button>
          </Row>
        </section>
        <section className="card">
          <h2>History</h2>
          <Row title="Record history" text="Stays on this PC">
            {flag('history', 'Record history')}
          </Row>
          <Row title="Keep it for" text="Older history is deleted on its own">
            <select
              className="field"
              aria-label="Keep history for"
              value={settings.historyDays}
              onChange={(e) => void change({ what: 'historyDays', value: Number(e.target.value) })}
            >
              {[1, 3, 7, 14, 30, 90].map((d) => (
                <option key={d} value={d}>
                  {d === 1 ? '1 day' : `${d} days`}
                </option>
              ))}
            </select>
          </Row>
          <Row title="Delete history" text={clearing ? 'This can’t be undone' : 'Removes everything recorded so far'}>
            {clearing && (
              <button type="button" className="btn" onClick={() => setClearing(false)}>
                Keep it
              </button>
            )}
            <button type="button" className={clearing ? 'btn danger' : 'btn'} onClick={() => (clearing ? void clear() : setClearing(true))}>
              {clearing ? 'Delete it all' : 'Delete'}
            </button>
          </Row>
        </section>
        <section className="card">
          <h2>VirusTotal</h2>
          <Row
            title={settings.virusTotalKey ? 'Your key is saved' : 'Show results in Vigil'}
            text={
              settings.virusTotalKey
                ? 'Protected by your Windows sign-in. Only a file’s fingerprint is sent, never the file'
                : 'Add a free key. Without one, the report opens in your browser'
            }
          >
            <KeyForm saved={settings.virusTotalKey} change={change} />
          </Row>
        </section>
        <p className="mu">Vigil {settings.version}</p>
      </div>
    </div>
  )
}
