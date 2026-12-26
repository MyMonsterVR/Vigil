import { useCallback, useEffect, useState } from 'react'
import { AppIcon } from '../components/AppIcon'
import { Switch } from '../components/Controls'
import { getBackend } from '../ipc/backend'
import type { StartupImpact, StartupItem } from '../ipc/types'
import { impactOf } from '../lib/impact'
import { useStore } from '../state/store'
import { showProblem } from '../state/ui'

const keyOf = (item: StartupItem) => `${item.entry.place} ${item.entry.key}`

export function Startup() {
  const helper = useStore((s) => s.helper)
  const [items, setItems] = useState<StartupItem[] | null>(null)
  const [impacts, setImpacts] = useState<StartupImpact[]>([])
  const [busy, setBusy] = useState<string | null>(null)

  const load = useCallback(async () => setItems(await (await getBackend()).startupItems()), [])

  useEffect(() => {
    load().catch(showProblem)
  }, [load])

  useEffect(() => {
    if (!helper) return
    getBackend()
      .then((b) => b.startupImpact())
      .then(setImpacts)
      .catch(console.error)
  }, [helper])

  const change = async (item: StartupItem, on: boolean) => {
    setBusy(keyOf(item))
    try {
      await (await getBackend()).switchStartup(item.entry, on)
    } catch (error) {
      showProblem(error)
    }
    await load().catch(showProblem)
    setBusy(null)
  }

  return (
    <div className="page">
      <div className="page-head">
        <h1>Startup</h1>
      </div>
      <div className="scroll">
        <section className="card">
          {items?.length === 0 && <p className="mu">No apps start with Windows.</p>}
          {!!items?.length && (
            <table className="list">
              <thead>
                <tr>
                  <th scope="col">App</th>
                  <th scope="col">Made by</th>
                  <th scope="col">Impact</th>
                  <th scope="col">Starts with Windows</th>
                </tr>
              </thead>
              <tbody>
                {items.map((item) => {
                  const impact = impactOf(item, impacts)
                  const locked = item.needsHelper && !helper
                  return (
                    <tr key={keyOf(item)}>
                      <th scope="row" title={item.path ?? undefined}>
                        <span className="with-icon">
                          <AppIcon path={item.path} />
                          <span>
                            {item.name}
                            {item.missing && <span className="mu"> The program is gone</span>}
                          </span>
                        </span>
                      </th>
                      <td className="mu">{item.company ?? 'Unknown'}</td>
                      <td className={impact ? undefined : 'mu'} title={impact?.detail ?? 'Windows has not measured this one'}>
                        {impact?.level ?? '–'}
                      </td>
                      <td title={locked ? 'Needs the admin helper' : undefined}>
                        <Switch
                          on={item.on}
                          label={`${item.name} starts with Windows`}
                          disabled={locked || busy === keyOf(item)}
                          onChange={(on) => void change(item, on)}
                        />
                      </td>
                    </tr>
                  )
                })}
              </tbody>
            </table>
          )}
        </section>
        <p className="mu">
          {helper ? 'Impact is what Windows measured the last time you signed in.' : 'Impact, and apps set up for all users, need the admin helper.'}
        </p>
      </div>
    </div>
  )
}
