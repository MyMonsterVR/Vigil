import { getBackend, type Backend } from '../ipc/backend'
import { Icon } from './Icon'
import './TitleBar.css'

const run = (action: (backend: Backend) => Promise<void>) => () => {
  getBackend().then(action).catch(console.error)
}

export function TitleBar() {
  return (
    <header className="titlebar" data-tauri-drag-region>
      <button type="button" aria-label="Minimize" onClick={run((b) => b.minimize())}>
        <Icon name="min" size={14} />
      </button>
      <button type="button" aria-label="Maximize" onClick={run((b) => b.toggleMaximize())}>
        <Icon name="max" size={14} />
      </button>
      <button type="button" aria-label="Close" className="close" onClick={run((b) => b.close())}>
        <Icon name="close" size={14} />
      </button>
    </header>
  )
}
