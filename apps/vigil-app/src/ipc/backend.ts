import { Channel, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type {
  Bootstrap,
  HelperState,
  HelperStatus,
  HistoryRange,
  Moment,
  QuitOutcome,
  QuitUpdate,
  Rule,
  RuleView,
  Sensor,
  SettingChange,
  Settings,
  Signature,
  Snapshot,
  StartupEntry,
  StartupImpact,
  StartupItem,
  VirusCheck,
} from './types'

export interface Backend {
  bootstrap(): Promise<Bootstrap>
  processHistory(id: string): Promise<number[]>
  onSnapshot(handler: (snapshot: Snapshot) => void): Promise<() => void>
  ready(): Promise<void>
  minimize(): Promise<void>
  toggleMaximize(): Promise<void>
  close(): Promise<void>
  quit(ids: string[], ask: boolean, onUpdate: (update: QuitUpdate) => void): Promise<QuitOutcome>
  cancelQuit(id: string): Promise<void>
  openAgain(id: string): Promise<void>
  suspend(ids: string[], on: boolean): Promise<void>
  restartServices(id: string): Promise<void>
  helperState(): Promise<HelperState>
  installHelper(): Promise<HelperState>
  replaceTaskManager(on: boolean): Promise<HelperStatus>
  cpuTemperature(on: boolean): Promise<HelperStatus>
  openTaskManager(): Promise<void>
  clearCache(): Promise<void>
  stopLinux(): Promise<void>
  showFile(id: string): Promise<void>
  icon(path: string): Promise<string | null>
  signatureOf(id: string): Promise<Signature>
  virusCheck(id: string): Promise<VirusCheck>
  openLink(link: string): Promise<void>
  sensors(): Promise<Sensor[]>
  historyRange(from: number, to: number, points: number): Promise<HistoryRange | null>
  historyAt(time: number): Promise<Moment | null>
  clearHistory(): Promise<void>
  rules(): Promise<RuleView[]>
  saveRules(rules: Rule[]): Promise<RuleView[]>
  startupItems(): Promise<StartupItem[]>
  startupImpact(): Promise<StartupImpact[]>
  switchStartup(entry: StartupEntry, on: boolean): Promise<void>
  settings(): Promise<Settings>
  changeSetting(change: SettingChange): Promise<Settings>
}

const tauriBackend: Backend = {
  bootstrap: () => invoke('bootstrap'),
  processHistory: (id) => invoke('process_history', { id }),
  onSnapshot: (handler) => listen<Snapshot>('snapshot', (event) => handler(event.payload)),
  ready: () => invoke('ready'),
  minimize: () => getCurrentWindow().minimize(),
  toggleMaximize: () => getCurrentWindow().toggleMaximize(),
  close: () => getCurrentWindow().close(),
  quit: (ids, ask, onUpdate) => {
    const updates = new Channel<QuitUpdate>()
    updates.onmessage = onUpdate
    return invoke('quit_process', { ids, ask, updates })
  },
  cancelQuit: (id) => invoke('cancel_quit', { id }),
  openAgain: (id) => invoke('open_again', { id }),
  suspend: (ids, on) => invoke('suspend_process', { ids, on }),
  restartServices: (id) => invoke('restart_services', { id }),
  helperState: () => invoke('helper_state'),
  installHelper: () => invoke('install_helper'),
  replaceTaskManager: (on) => invoke('replace_task_manager', { on }),
  cpuTemperature: (on) => invoke('cpu_temperature', { on }),
  openTaskManager: () => invoke('open_task_manager'),
  clearCache: () => invoke('clear_cache'),
  stopLinux: () => invoke('stop_linux'),
  showFile: (id) => invoke('show_file', { id }),
  icon: (path) => invoke('icon', { path }),
  signatureOf: (id) => invoke('signature_of', { id }),
  virusCheck: (id) => invoke('virus_check', { id }),
  openLink: (link) => invoke('open_link', { link }),
  sensors: () => invoke('sensors'),
  historyRange: (from, to, points) => invoke('history_range', { from, to, points }),
  historyAt: (time) => invoke('history_at', { time }),
  clearHistory: () => invoke('clear_history'),
  rules: () => invoke('rules'),
  saveRules: (rules) => invoke('save_rules', { rules }),
  startupItems: () => invoke('startup_items'),
  startupImpact: () => invoke('startup_impact'),
  switchStartup: (entry, on) => invoke('switch_startup', { entry, on }),
  settings: () => invoke('settings'),
  changeSetting: (change) => invoke('change_setting', { change }),
}

export async function getBackend(): Promise<Backend> {
  if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
    return (await import('./mock')).mockBackend
  }
  return tauriBackend
}
