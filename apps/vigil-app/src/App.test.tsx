import { StrictMode } from 'react'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import App from './App'
import type { Backend } from './ipc/backend'
import type { Snapshot } from './ipc/types'
import { startFeed } from './state/feed'
import { initialState, useStore } from './state/store'
import { useUi } from './state/ui'
import { bootstrap, proc, snapshot } from './test-fixtures'

const fake = vi.hoisted(() => ({
  emit: new Set<(s: Snapshot) => void>(),
  backend: {} as Backend,
}))

vi.mock('./ipc/backend', () => ({ getBackend: async () => fake.backend }))

const procs = [proc('1', { name: 'Big', cpu: 30 }), proc('2', { name: 'Small', cpu: 2, user: null, company: null })]
const emit = (s: Snapshot) => act(() => fake.emit.forEach((f) => f(s)))

beforeEach(() => {
  window.history.replaceState(null, '', '#/processes')
  useStore.setState(initialState())
  useUi.setState({ quit: null, toast: null, freeing: false, rules: null, helper: null })
  fake.emit.clear()
  fake.backend = {
    bootstrap: vi.fn(async () => bootstrap(snapshot(1000, procs))),
    processHistory: vi.fn(async () => [1, 2, 3]),
    onSnapshot: async (handler) => {
      fake.emit.add(handler)
      return () => fake.emit.delete(handler)
    },
    ready: vi.fn(async () => {}),
    quit: vi.fn(async () => ({ result: 'closed', again: '1' }) as const),
    openAgain: vi.fn(async () => {}),
    helperState: vi.fn(async () => ({ service: 'missing', connected: false, status: null }) as const),
    icon: vi.fn(async () => null),
    signatureOf: vi.fn(async () => ({ state: 'missing' }) as const),
    rules: vi.fn(async () => []),
    saveRules: vi.fn(async () => []),
    minimize: vi.fn(async () => {}),
    toggleMaximize: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
  } as Partial<Backend> as Backend
})

afterEach(cleanup)

const mount = async () => {
  render(
    <StrictMode>
      <App />
    </StrictMode>,
  )
  await screen.findByRole('treegrid')
}

test('shows the window once, subscribes once and selects the busiest group', async () => {
  await mount()
  expect(fake.backend.ready).toHaveBeenCalledTimes(1)
  expect(fake.emit.size).toBe(1)
  expect(screen.getByRole('heading', { name: 'Big' })).toBeInTheDocument()
})

test('arrow keys select rows and missing details are honest', async () => {
  await mount()
  fireEvent.keyDown(screen.getByRole('treegrid'), { key: 'ArrowDown' })
  expect(screen.getByRole('heading', { name: 'Small' })).toBeInTheDocument()
  expect(screen.getByText('Another account')).toBeInTheDocument()
  expect(screen.getByText('Unknown')).toBeInTheDocument()
  expect(screen.getAllByTitle('Needs the admin helper')[0]).toHaveTextContent('–')
})

test('keeps the last data when the selected process closes', async () => {
  await mount()
  await emit(snapshot(2000, [procs[1]]))
  expect(screen.getByRole('heading', { name: 'Big' })).toBeInTheDocument()
  expect(screen.getByText('This process has closed')).toBeInTheDocument()
})

test('a gap in snapshots reloads history', async () => {
  const stop = startFeed()
  await act(async () => {})
  expect(fake.backend.bootstrap).toHaveBeenCalledTimes(1)
  await emit(snapshot(2000, procs))
  expect(fake.backend.bootstrap).toHaveBeenCalledTimes(1)
  fake.backend.bootstrap = vi.fn(async () => bootstrap(snapshot(9000, procs)))
  await emit(snapshot(9000, procs))
  expect(fake.backend.bootstrap).toHaveBeenCalledTimes(1)
  expect(useStore.getState().history.map((t) => t.timeMs)).toEqual([9000])
  stop()
  expect(fake.emit.size).toBe(0)
})

test('a failed bootstrap offers a retry', async () => {
  fake.backend.bootstrap = vi.fn(async () => Promise.reject(new Error('boom')))
  render(<App />)
  expect(await screen.findByRole('alert')).toHaveTextContent('boom')
  fake.backend.bootstrap = vi.fn(async () => bootstrap(snapshot(1000, procs)))
  fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
  expect(await screen.findByRole('treegrid')).toBeInTheDocument()
})

test('find what is slow goes to processes sorted by CPU', async () => {
  window.history.replaceState(null, '', '#/overview')
  useStore.setState(initialState())
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Find what’s slow' }))
  expect(screen.getByRole('treegrid')).toBeInTheDocument()
  expect(screen.getByRole('columnheader', { name: /CPU/ })).toHaveAttribute('aria-sort', 'descending')
  expect(screen.getByRole('row', { name: /Big/ })).toHaveAttribute('aria-selected', 'true')
})

test('rows hold still under the pointer and re-sort when it leaves', async () => {
  await mount()
  const names = () => screen.getAllByRole('rowheader').map((c) => c.textContent)
  const body = screen.getAllByRole('rowgroup')[1]
  fireEvent.pointerEnter(body)
  await emit(snapshot(2000, [proc('1', { name: 'Big', cpu: 1 }), proc('2', { name: 'Small', cpu: 50 })]))
  expect(names()).toEqual(['Big', 'Small'])
  fireEvent.pointerLeave(body)
  expect(names()).toEqual(['Small', 'Big'])
})

test('a quick force quit only shows a toast that can open the app again', async () => {
  await mount()
  fireEvent.click(screen.getByRole('button', { name: 'Force quit' }))
  expect(await screen.findByText('Big closed')).toBeInTheDocument()
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(fake.backend.quit).toHaveBeenCalledWith(['1'], true, expect.any(Function))
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Open again' })))
  expect(fake.backend.openAgain).toHaveBeenCalledWith('1')
})

test('a critical process is refused with the reason', async () => {
  fake.backend.quit = vi.fn(async () => ({ result: 'refused', why: { reason: 'critical' } }) as const)
  await mount()
  fireEvent.keyDown(screen.getByRole('treegrid'), { key: 'Delete' })
  expect(await screen.findByRole('dialog', { name: 'Quitting this will crash Windows' })).toBeInTheDocument()
  fireEvent.click(screen.getByRole('button', { name: 'Keep it running' }))
  expect(screen.queryByRole('dialog')).toBeNull()
})

test('access denied without the helper offers to set it up', async () => {
  fake.backend.quit = vi.fn(async (_ids, _ask, update) => {
    update({ step: 'end', progress: 'denied' })
    update({ step: 'admin', progress: 'noHelper' })
    return { result: 'needsHelper' } as const
  })
  await mount()
  fireEvent.click(screen.getByRole('button', { name: 'Force quit' }))
  expect(await screen.findByRole('dialog', { name: 'Big needs admin rights to close' })).toHaveTextContent('Access denied')
  expect(screen.getByRole('button', { name: 'Set up and close it' })).toBeEnabled()
})
