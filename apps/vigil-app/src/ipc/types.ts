export interface MachineInfo {
  cpuName: string
  logicalCpus: number
  memTotal: number
  baseMhz: number
  memInstalled: number
  virtualization: boolean
  caches: number[]
  hardware: {
    cores: number | null
    memKind: string | null
    memSpeed: number | null
    memSticks: number
    memSlots: number
    memForm: string | null
    sockets: number
  }
}

export interface Totals {
  starting: boolean
  timeMs: number
  cpu: number
  cpuMhz: number
  cpuTemp: number | null
  cpuWatts: number | null
  cores: number[]
  gpu: number
  memUsed: number
  memCached: number
  memCommit: number
  memCommitLimit: number
  memKernel: number
  memPagedPool: number
  memNonPagedPool: number
  memAvailable: number
  memModified: number | null
  memFree: number | null
  memCompressed: number
  handles: number
  diskRead: number
  diskWrite: number
  diskBusy: number
  netDown: number
  netUp: number
  processes: number
  threads: number
  uptimeS: number
  gpus: GpuUse[]
  disks: DiskUse[]
  nets: NetUse[]
}

export interface EngineUse {
  name: string
  usage: number
}

export interface GpuUse {
  id: string
  name: string
  usage: number
  memUsed: number
  memTotal: number
  memReserved: number
  sharedUsed: number
  sharedTotal: number
  engines: EngineUse[]
  driverVersion: string | null
  driverDate: string | null
  directx: string | null
  location: string | null
  temp: number | null
  hotSpot: number | null
  memTemp: number | null
  watts: number | null
  fanRpm: number | null
}

export interface DiskUse {
  id: string
  name: string
  letters: string
  size: number
  read: number
  write: number
  busy: number
  responseMs: number
  temp: number | null
  kind: string | null
  formatted: number
  free: number
  system: boolean
  pageFile: boolean
}

export interface NetUse {
  id: string
  name: string
  hardware: string
  down: number
  up: number
  linkBps: number
  kind: string | null
  ipv4: string[]
  ipv6: string[]
  dnsName: string | null
  wifiName: string | null
  wifiBars: number | null
}

export type ProcKind = 'user' | 'system' | 'protected' | 'critical'

export interface ProcSample {
  id: string
  group: string
  pid: number
  name: string
  exe: string
  path: string | null
  company: string | null
  user: string | null
  kind: ProcKind
  service: boolean
  cpu: number
  gpu: number
  mem: number
  disk: number
  net: number | null
  threads: number
  startedMs: number
  hasWindow: boolean
  hung: boolean
  suspended: boolean
}

export interface Snapshot {
  totals: Totals
  procs: ProcSample[]
  helper: boolean
}

export interface Bootstrap {
  info: MachineInfo
  history: Totals[]
  snapshot: Snapshot | null
}

export type Refusal =
  | { reason: 'gone' | 'protected' | 'critical' | 'wouldFreeze' | 'own' | 'accessDenied' }
  | { reason: 'failed'; message: string }

export type QuitStep = 'ask' | 'end' | 'admin'
export type QuitProgress = 'working' | 'done' | 'noAnswer' | 'denied' | 'failed' | 'noHelper'

export interface QuitUpdate {
  step: QuitStep
  progress: QuitProgress
}

export type QuitOutcome =
  | { result: 'closed'; again: string | null }
  | { result: 'cancelled' }
  | { result: 'needsHelper' }
  | { result: 'refused'; why: Refusal }

export type CpuSensor = 'off' | 'driverMissing' | 'unsupported' | 'on'

export interface HelperStatus {
  replacesTaskManager: boolean
  cpuSensor: CpuSensor
}

export interface HelperState {
  service: 'missing' | 'stopped' | 'running'
  connected: boolean
  status: HelperStatus | null
}

export interface Sensor {
  part: 'cpu' | 'gpu' | 'disk'
  group: string
  name: string
  unit: 'celsius' | 'watts' | 'rpm'
  now: number
  low: number
  high: number
}

export type LaneKind = 'cpu' | 'cpuTemp' | 'mem' | 'gpu' | 'gpuTemp' | 'disk' | 'diskTemp' | 'net'

export interface Lane {
  id: string
  kind: LaneKind
  device: string | null
  values: (number | null)[]
}

export interface HistoryRange {
  from: number
  to: number
  oldest: number | null
  lanes: Lane[]
}

export interface AppUse {
  name: string
  count: number
  cpu: number
  gpu: number
  mem: number
  disk: number
  net: number | null
}

export interface Moment {
  timeMs: number
  cpu: number
  mem: number
  apps: AppUse[]
}

export type When = { type: 'always' } | { type: 'fullScreen' } | { type: 'running'; exe: string; name: string }
export type Metric = 'cpu' | 'cpuTemp' | 'memory' | 'gpu' | 'gpuTemp' | 'diskBusy' | 'diskTemp'

export type RuleKind =
  | { type: 'cap'; exe: string; name: string; percent: number; when: When }
  | { type: 'alert'; metric: Metric; device: string | null; above: number; seconds: number }
  | { type: 'leak' }

export type Rule = { id: string; on: boolean } & RuleKind

export interface RuleView {
  rule: Rule
  state: { active: boolean; problem: string | null }
}

export interface StartupEntry {
  place: 'userRun' | 'machineRun' | 'machineRun32' | 'userFolder' | 'machineFolder' | 'package'
  key: string
}

export interface StartupItem {
  entry: StartupEntry
  name: string
  company: string | null
  path: string | null
  missing: boolean
  on: boolean
  needsHelper: boolean
}

export interface StartupImpact {
  path: string
  cpuMs: number
  disk: number
}

export type Signature = { state: 'valid'; by: string } | { state: 'broken' | 'missing' | 'unknown' }

export type VirusCheck =
  | { how: 'noKey'; hash: string }
  | {
      how: 'verdict'
      verdict: { state: 'known'; flagged: number; total: number; hash: string } | { state: 'unknown'; hash: string }
    }

export interface Settings {
  keepRunning: boolean
  startWithWindows: boolean
  history: boolean
  historyDays: number
  virusTotalKey: boolean
  version: string
}

export type SettingChange =
  | { what: 'keepRunning' | 'startWithWindows' | 'history'; value: boolean }
  | { what: 'historyDays'; value: number }
  | { what: 'virusTotalKey'; value: string }
