import { create } from 'zustand'
import { getBackend } from '../ipc/backend'
import type { HelperState, QuitOutcome, QuitUpdate, Rule, RuleView } from '../ipc/types'
import { problemText } from '../lib/problem'
import type { Subject } from '../lib/subject'
import { useStore } from './store'

export type Target = Pick<Subject, 'name' | 'kind' | 'members'>

export interface QuitJob {
  target: Target
  steps: QuitUpdate[]
  outcome: QuitOutcome | null
  visible: boolean
  restart: boolean
}

interface Toast {
  id: number
  text: string
  action?: { label: string; run: () => void }
}

interface Ui {
  helper: HelperState | null
  installing: boolean
  quit: QuitJob | null
  freeing: boolean
  toast: Toast | null
  rules: RuleView[] | null
  ruleFor: { exe: string; name: string } | null
}

export const useUi = create<Ui>()(() => ({
  helper: null,
  installing: false,
  quit: null,
  freeing: false,
  toast: null,
  rules: null,
  ruleFor: null,
}))

const set = useUi.setState
const SHOW_AFTER_MS = 500

let toasts = 0

export const toast = (text: string, action?: Toast['action']) => set({ toast: { id: ++toasts, text, action } })
export const dismissToast = (id: number) => set((s) => (s.toast?.id === id ? { toast: null } : s))
export const showProblem = (error: unknown) => toast(problemText(error))

export async function refreshHelper() {
  const backend = await getBackend()
  set({ helper: await backend.helperState() })
}

export async function installHelper() {
  set({ installing: true })
  try {
    const backend = await getBackend()
    set({ helper: await backend.installHelper() })
    toast('Admin helper is running')
  } catch (error) {
    showProblem(error)
  } finally {
    set({ installing: false })
  }
}

export async function openAgain(id: string, name: string) {
  try {
    await (await getBackend()).openAgain(id)
    toast(`Started ${name}`)
  } catch (error) {
    toast(`Could not start ${name}. ${problemText(error)}`)
  }
}

export async function forceQuit(target: Target, restart = false) {
  if (useUi.getState().quit) return
  const job: QuitJob = { target, steps: [], outcome: null, visible: false, restart }
  set({ quit: job })
  const change = (edit: (job: QuitJob) => Partial<QuitJob>) =>
    set((s) => (s.quit?.target === target ? { quit: { ...s.quit, ...edit(s.quit) } } : s))
  const timer = setTimeout(() => change(() => ({ visible: true })), SHOW_AFTER_MS)
  let outcome: QuitOutcome
  try {
    const backend = await getBackend()
    outcome = await backend.quit(target.members, true, (update) =>
      change((job) => ({ steps: [...job.steps.filter((s) => s.step !== update.step), update] })),
    )
  } catch (error) {
    outcome = { result: 'refused', why: { reason: 'failed', message: problemText(error) } }
  }
  clearTimeout(timer)
  const shown = useUi.getState().quit?.visible ?? false
  if (outcome.result === 'cancelled') {
    set({ quit: null })
  } else if (outcome.result === 'closed') {
    const { again } = outcome
    if (restart || !shown) set({ quit: null })
    else change(() => ({ outcome }))
    if (restart && again) await openAgain(again, target.name)
    else if (restart) toast(`${target.name} closed, but Vigil could not start it again`)
    else if (!shown) {
      toast(`${target.name} closed`, again ? { label: 'Open again', run: () => void openAgain(again, target.name) } : undefined)
    }
  } else if (outcome.result === 'refused' && outcome.why.reason === 'gone') {
    set({ quit: null })
    toast(`${target.name} has already closed`)
  } else {
    change(() => ({ outcome, visible: true }))
  }
}

export const closeQuit = () => set({ quit: null })

export async function cancelQuit() {
  const job = useUi.getState().quit
  if (!job) return
  if (job.outcome) return closeQuit()
  await (await getBackend()).cancelQuit(job.target.members[0])
}

export async function restart(subject: Subject) {
  if (!subject.service) return forceQuit(subject, true)
  try {
    await (await getBackend()).restartServices(subject.id)
    toast(`${subject.name} restarted`)
  } catch (error) {
    toast(`Could not restart ${subject.name}. ${problemText(error)}`)
  }
}

export async function setSuspended(subject: Subject, on: boolean) {
  try {
    await (await getBackend()).suspend(subject.members, on)
  } catch (error) {
    toast(`Could not ${on ? 'suspend' : 'resume'} ${subject.name}. ${problemText(error)}`)
  }
}

export const openFreeMemory = () => set({ freeing: true })
export const closeFreeMemory = () => set({ freeing: false })

export async function loadRules() {
  set({ rules: await (await getBackend()).rules() })
}

export async function saveRules(rules: Rule[]) {
  try {
    set({ rules: await (await getBackend()).saveRules(rules) })
    return true
  } catch (error) {
    showProblem(error)
    return false
  }
}

export function addRuleFor({ exe, name }: { exe: string; name: string }) {
  set({ ruleFor: { exe, name } })
  useStore.getState().go('rules')
}
