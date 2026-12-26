import { Inspector } from './Inspector'
import { ProcessTable } from './ProcessTable'
import { useStore } from '../state/store'
import { openFreeMemory } from '../state/ui'
import './Processes.css'

export function Processes() {
  const query = useStore((s) => s.query)
  const setQuery = useStore((s) => s.setQuery)
  return (
    <div className="page">
      <div className="page-head">
        <h1>Processes</h1>
        <input
          type="search"
          className="search"
          value={query}
          placeholder="Name, PID or publisher"
          aria-label="Search processes"
          spellCheck={false}
          onChange={(e) => setQuery(e.target.value)}
        />
        <button type="button" className="btn" onClick={openFreeMemory}>
          Free up memory
        </button>
      </div>
      <div className="processes card">
        <ProcessTable />
        <Inspector />
      </div>
    </div>
  )
}
