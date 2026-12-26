import { useEffect } from 'react'
import { useStore, type Screen } from '../state/store'
import { installHelper, refreshHelper, useUi } from '../state/ui'
import { Icon } from './Icon'
import './Sidebar.css'

const ITEMS: { screen: Screen; label: string }[] = [
  { screen: 'overview', label: 'Overview' },
  { screen: 'processes', label: 'Processes' },
  { screen: 'performance', label: 'Performance' },
  { screen: 'history', label: 'History' },
  { screen: 'sensors', label: 'Sensors' },
  { screen: 'rules', label: 'Rules' },
  { screen: 'startup', label: 'Startup' },
  { screen: 'settings', label: 'Settings' },
]

function HelperBox() {
  const helper = useUi((s) => s.helper)
  const installing = useUi((s) => s.installing)
  const connected = useStore((s) => s.helper)

  useEffect(() => {
    refreshHelper().catch(console.error)
  }, [connected])

  if (!helper) return null
  if (helper.connected) {
    return (
      <div className="helper" title="Admin helper running">
        <b>
          <Icon name="shield" size={15} />
          <span className="label">Admin helper running</span>
        </b>
        <span className="label">Force quit works without a prompt</span>
      </div>
    )
  }
  return (
    <div className="helper off" title="Admin helper is off">
      <b>
        <Icon name="shield" size={15} />
        <span className="label">Admin helper is off</span>
      </b>
      <span className="label">Some apps can’t be closed without it</span>
      <button type="button" className="btn" disabled={installing} onClick={() => void installHelper()}>
        <Icon name="shield" size={15} />
        <span className="label">{installing ? 'Setting up…' : 'Turn on'}</span>
      </button>
    </div>
  )
}

export function Sidebar() {
  const current = useStore((s) => s.screen)
  const go = useStore((s) => s.go)
  return (
    <nav className="sidebar" aria-label="Vigil">
      <div className="logo" data-tauri-drag-region>
        <span className="logo-mark">
          <Icon name="pulse" size={20} />
        </span>
        <span className="label">Vigil</span>
      </div>
      {ITEMS.map(({ screen, label }) => (
        <button
          key={screen}
          type="button"
          className="nav"
          title={label}
          aria-current={current === screen ? 'page' : undefined}
          onClick={() => go(screen)}
        >
          <Icon name={screen} />
          <span className="label">{label}</span>
        </button>
      ))}
      <HelperBox />
    </nav>
  )
}
