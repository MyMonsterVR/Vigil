import { useEffect, useState } from 'react'
import { getBackend } from '../ipc/backend'
import { Icon } from './Icon'

const known = new Map<string, string | null>()
const loading = new Map<string, Promise<void>>()

function load(path: string) {
  let job = loading.get(path)
  if (!job) {
    job = getBackend()
      .then((b) => b.icon(path))
      .then((found) => void known.set(path, found))
      .catch(() => void known.set(path, null))
      .finally(() => loading.delete(path))
    loading.set(path, job)
  }
  return job
}

export function AppIcon({ path, size = 18 }: { path: string | null; size?: number }) {
  const [, refresh] = useState(0)

  useEffect(() => {
    if (!path || known.has(path)) return
    let current = true
    void load(path).then(() => current && refresh((n) => n + 1))
    return () => {
      current = false
    }
  }, [path])

  const source = path ? known.get(path) : null
  return (
    <span className="app-icon" style={{ width: size, height: size }} aria-hidden="true">
      {source ? <img src={source} width={size} height={size} alt="" draggable={false} /> : <Icon name="app" size={size} />}
    </span>
  )
}
