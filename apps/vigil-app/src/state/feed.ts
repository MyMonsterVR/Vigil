import { getBackend, type Backend } from '../ipc/backend'
import type { Snapshot } from '../ipc/types'
import { hasGap } from '../lib/series'
import { useStore } from './store'

export function startFeed(connect: () => Promise<Backend> = getBackend) {
  let stopped = false
  let unlisten: (() => void) | undefined
  let pending: Snapshot[] | null = []
  let backend: Backend

  async function load() {
    const bootstrap = await backend.bootstrap()
    if (stopped) return
    useStore.getState().load(bootstrap)
    flush()
  }

  function flush() {
    const queued = pending ?? []
    pending = null
    for (const snapshot of queued) useStore.getState().apply(snapshot)
  }

  function receive(snapshot: Snapshot) {
    if (stopped) return
    if (pending) {
      pending = [...pending.slice(-4), snapshot]
    } else if (hasGap(useStore.getState().history, snapshot.totals)) {
      pending = [snapshot]
      load().catch(flush)
    } else {
      useStore.getState().apply(snapshot)
    }
  }

  async function run() {
    backend = await connect()
    const off = await backend.onSnapshot(receive)
    if (stopped) return off()
    unlisten = off
    await load()
  }

  run().catch((error: unknown) => {
    if (!stopped) useStore.getState().fail(String(error))
  })

  return () => {
    stopped = true
    unlisten?.()
  }
}
