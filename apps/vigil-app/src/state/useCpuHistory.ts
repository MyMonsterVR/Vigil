import { useEffect, useState } from 'react'
import { getBackend } from '../ipc/backend'
import { appendCapped, sumAlignedEnd } from '../lib/series'
import { useStore } from './store'

interface History {
  key: string | null
  values: number[]
}

let lastShown: History = { key: null, values: [] }

export function useCpuHistory() {
  const key = useStore((s) => s.selected)
  const epoch = useStore((s) => s.epoch)
  const [state, setState] = useState(() => lastShown)

  useEffect(() => {
    lastShown = state
  }, [state])

  useEffect(() => {
    if (!key || useStore.getState().closed) return
    let cancelled = false
    let unsubscribe: (() => void) | undefined
    const members = useStore.getState().subject?.members ?? []

    async function load() {
      const backend = await getBackend()
      const series = await Promise.all(members.map((id) => backend.processHistory(id).catch(() => [])))
      if (cancelled) return
      setState({ key, values: sumAlignedEnd(series) })
      unsubscribe = useStore.subscribe((s, previous) => {
        if (s.history === previous.history || s.closed || s.selected !== key || !s.subject) return
        const { cpu } = s.subject
        setState((current) => ({ key, values: appendCapped(current.values, cpu) }))
      })
    }

    load().catch(() => {})
    return () => {
      cancelled = true
      unsubscribe?.()
    }
  }, [key, epoch])

  return state.key === key ? state.values : []
}
