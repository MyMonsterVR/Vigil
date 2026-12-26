import { useEffect, type ComponentType } from 'react'
import { Overlays } from './components/Overlays'
import { Sidebar } from './components/Sidebar'
import { TitleBar } from './components/TitleBar'
import { getBackend } from './ipc/backend'
import { History } from './screens/History'
import { Overview } from './screens/Overview'
import { Performance } from './screens/Performance'
import { Processes } from './screens/Processes'
import { Rules } from './screens/Rules'
import { Sensors } from './screens/Sensors'
import { SettingsScreen } from './screens/Settings'
import { Startup } from './screens/Startup'
import { startFeed } from './state/feed'
import { useStore, type Screen } from './state/store'
import './App.css'

const VIEWS: Record<Screen, ComponentType> = {
  overview: Overview,
  processes: Processes,
  performance: Performance,
  history: History,
  sensors: Sensors,
  rules: Rules,
  startup: Startup,
  settings: SettingsScreen,
}

let shown = false

function showWindow() {
  if (shown) return
  shown = true
  getBackend()
    .then((b) => b.ready())
    .catch(console.error)
}

function Pending() {
  const error = useStore((s) => s.error)
  const retry = useStore((s) => s.retry)
  if (error) {
    return (
      <div className="page">
        <div className="card failure" role="alert">
          <h1>Could not read processes</h1>
          <p>{error}</p>
          <button type="button" className="btn primary" onClick={retry}>
            Try again
          </button>
        </div>
      </div>
    )
  }
  return (
    <div className="page" role="status">
      <div className="page-head">
        <span className="reading">Reading processes…</span>
      </div>
      <div className="skeleton tall" />
      <div className="skeleton" />
    </div>
  )
}

export default function App() {
  const screen = useStore((s) => s.screen)
  const attempt = useStore((s) => s.attempt)
  const ready = useStore((s) => s.groups !== null && s.info !== null)

  const View = VIEWS[screen]

  useEffect(showWindow, [])
  useEffect(() => startFeed(), [attempt])

  return (
    <div className="shell">
      <Sidebar />
      <main>
        <TitleBar />
        {ready ? <View /> : <Pending />}
      </main>
      <Overlays />
    </div>
  )
}
