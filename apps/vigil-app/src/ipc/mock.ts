import type { Backend } from './backend'
import type { Bootstrap, HelperStatus, HistoryRange, Lane, MachineInfo, ProcKind, ProcSample, QuitUpdate, Rule, RuleView, Settings, Snapshot, StartupItem, Totals } from './types'

const MB = 1024 * 1024
const GB = 1024 * MB
const LENGTH = 120

let seed = 7
const random = () => {
  seed = (seed * 16807) % 2147483647
  return seed / 2147483647
}

const info: MachineInfo = {
  cpuName: 'AMD Ryzen 7 7800X3D 8-Core Processor',
  logicalCpus: 16,
  memTotal: 63.7 * GB,
  baseMhz: 4201,
  memInstalled: 64 * GB,
  virtualization: true,
  caches: [512 * 1024, 8 * MB, 96 * MB],
  hardware: { cores: 8, memKind: 'DDR5', memSpeed: 6000, memSticks: 2, memSlots: 4, memForm: 'DIMM', sockets: 1 },
}

interface Template {
  name: string
  exe: string
  company: string | null
  user: string | null
  kind: ProcKind
  count: number
  cpu: number
  gpu: number
  mem: number
  disk: number
  window?: boolean
  hung?: boolean
  suspended?: boolean
}

const t = (
  name: string,
  exe: string,
  company: string | null,
  cpu: number,
  gpu: number,
  memMb: number,
  diskMb: number,
  rest: Partial<Template> = {},
): Template => ({
  name,
  exe,
  company,
  cpu,
  gpu,
  mem: memMb * MB,
  disk: diskMb * MB,
  user: 'Rasmus',
  kind: 'user',
  count: 1,
  ...rest,
})

const system = { user: 'SYSTEM', kind: 'system' as const }

const templates: Template[] = [
  t('Cyberpunk 2077', 'Cyberpunk2077.exe', 'CD PROJEKT S.A.', 34, 88, 11400, 2.1, { window: true }),
  t('rust-analyzer', 'rust-analyzer.exe', null, 6.4, 0, 2900, 0.4),
  t('Brave Browser', 'brave.exe', 'Brave Software, Inc.', 4.1, 2, 3800, 0.6, { count: 24, window: true }),
  t('Antimalware Service Executable', 'MsMpEng.exe', 'Microsoft Corporation', 2.8, 0, 410, 1.9, { user: null, kind: 'protected' }),
  t('Vmmem WSL', 'vmmemWSL', 'Microsoft Corporation', 1.9, 0, 6300, 0.2),
  t('Discord', 'Discord.exe', 'Discord Inc.', 1.2, 0, 1400, 0.1, { count: 6, window: true }),
  t('System', 'System', 'Microsoft Corporation', 1.1, 0, 150, 0.3, { user: 'SYSTEM', kind: 'protected' }),
  t('Desktop Window Manager', 'dwm.exe', 'Microsoft Corporation', 0.9, 2, 310, 0, { user: 'DWM-1', kind: 'system' }),
  t('Surge', 'surge.exe', null, 0.6, 0, 210, 71, { window: true }),
  t('Steam', 'steam.exe', 'Valve Corporation', 0.4, 0, 620, 0, { count: 4, window: true }),
  t('Windows Explorer', 'explorer.exe', 'Microsoft Corporation', 0.3, 0, 240, 0.1, { window: true }),
  t('updater_x64.exe', 'updater_x64.exe', null, 0.3, 0, 60, 0.2),
  t('Visual Studio Code', 'Code.exe', 'Microsoft Corporation', 1.4, 1, 1900, 0.3, { count: 14, window: true }),
  t('Windows Terminal', 'WindowsTerminal.exe', 'Microsoft Corporation', 0.2, 0, 180, 0, { count: 5, window: true }),
  t('Photos', 'Photos.exe', 'Microsoft Corporation', 0, 0, 90, 0, { suspended: true }),
  t('Service Host: DCOM Server Process Launcher', 'svchost.exe', 'Microsoft Corporation', 0.1, 0, 22, 0, { ...system, kind: 'critical' }),
  t('Client Server Runtime Process', 'csrss.exe', 'Microsoft Corporation', 0.2, 0, 6, 0, { user: null, kind: 'critical' }),
  t('RGB Control Service', 'RgbService.exe', 'Lumen Labs', 0, 0, 450, 0, { ...system, hung: true }),
]

const fillers: [string, string, string | null][] = [
  ['Service Host', 'svchost.exe', 'Microsoft Corporation'],
  ['Runtime Broker', 'RuntimeBroker.exe', 'Microsoft Corporation'],
  ['NVIDIA Container', 'nvcontainer.exe', 'NVIDIA Corporation'],
  ['Audio Device Graph Isolation', 'audiodg.exe', 'Microsoft Corporation'],
  ['Console Window Host', 'conhost.exe', 'Microsoft Corporation'],
  ['Search Indexer', 'SearchIndexer.exe', 'Microsoft Corporation'],
  ['Spooler SubSystem App', 'spoolsv.exe', 'Microsoft Corporation'],
  ['WMI Provider Host', 'WmiPrvSE.exe', 'Microsoft Corporation'],
  ['node', 'node.exe', null],
  ['Logitech Agent', 'lghub_agent.exe', 'Logitech'],
  ['CrashPad Handler', 'crashpad_handler.exe', null],
]

interface Entry {
  sample: ProcSample
  base: Template
  drift: number
  history: number[]
}

let helper = true
let nextPid = 1000
const bootMs = Date.now() - 3 * 86400e3 - 4 * 3600e3

function spawn(base: Template, group: string | null, index: number): Entry {
  nextPid += 4 * (1 + Math.floor(random() * 12))
  const id = `${nextPid}-${index}`
  const share = base.count > 1 ? (index === 0 ? 0.3 : 0.7 / (base.count - 1)) : 1
  const scaled = { ...base, cpu: base.cpu * share, gpu: base.gpu * share, mem: base.mem * share, disk: base.disk * share }
  return {
    base: scaled,
    drift: 0,
    history: [],
    sample: {
      id,
      group: group ?? id,
      pid: nextPid,
      name: base.name,
      exe: base.exe,
      path: base.user === null ? null : `C:\\Program Files\\${base.company ?? base.name}\\${base.exe}`,
      company: base.company,
      user: base.user,
      kind: base.kind,
      service: base.kind === 'system' || base.kind === 'critical',
      cpu: 0,
      gpu: 0,
      mem: scaled.mem,
      disk: 0,
      net: helper ? base.disk * share * 0.3 : null,
      threads: 2 + Math.floor(random() * 40),
      startedMs: random() > 0.7 ? Date.now() - random() * 3600e3 : bootMs + random() * 3600e3,
      hasWindow: index === 0 && !!base.window,
      hung: !!base.hung,
      suspended: !!base.suspended,
    },
  }
}

const entries: Entry[] = []
for (const base of templates) {
  let group: string | null = null
  for (let i = 0; i < base.count; i++) {
    const entry = spawn(base, group, i)
    group ??= entry.sample.id
    entries.push(entry)
  }
}

function filler(i: number) {
  const [name, exe, company] = fillers[i % fillers.length]
  const isSystem = i % 3 !== 0
  return spawn(
    t(name, exe, company, random() > 0.85 ? random() * 0.3 : 0, 0, 3 + random() * 60, random() > 0.93 ? random() * 0.1 : 0, {
      user: isSystem ? (i % 7 === 1 ? null : 'SYSTEM') : 'Rasmus',
      kind: isSystem ? 'system' : 'user',
    }),
    null,
    0,
  )
}

for (let i = 0; entries.length < 450; i++) entries.push(filler(i))

const status: HelperStatus = { replacesTaskManager: false, cpuSensor: 'off' }
const history: Totals[] = []
let tick = 0

function step(timeMs: number) {
  tick++
  let cpu = 0.4
  let gpu = 0
  let mem = 3 * GB
  let disk = 0
  let threads = 0
  for (const e of entries) {
    e.drift = e.drift * 0.86 + (random() - 0.5) * 0.13
    const wobble = Math.max(0, 1 + e.drift + 0.09 * Math.sin(tick / 17 + e.sample.pid) + (random() > 0.985 ? 0.35 : 0))
    const idle = e.sample.hung || e.sample.suspended
    e.sample = {
      ...e.sample,
      cpu: idle ? 0 : e.base.cpu * wobble,
      gpu: idle ? 0 : e.base.gpu * (1 + (wobble - 1) * 0.25),
      disk: idle ? 0 : e.base.disk * wobble,
    }
    e.history.push(e.sample.cpu)
    if (e.history.length > LENGTH) e.history.shift()
    cpu += e.sample.cpu
    gpu += e.sample.gpu
    mem += e.sample.mem
    disk += e.sample.disk
    threads += e.sample.threads
  }
  const net = Math.max(0, 70 + 22 * Math.sin(tick / 9) + (random() - 0.5) * 14) * MB
  history.push({
    starting: false,
    timeMs,
    cpu: Math.min(100, cpu),
    cpuMhz: 4750 + 200 * Math.sin(tick / 11),
    cpuTemp: helper && status.cpuSensor === 'on' ? 52 + cpu * 0.3 : null,
    cpuWatts: helper && status.cpuSensor === 'on' ? 30 + cpu * 0.7 : null,
    cores: Array.from({ length: 16 }, (_, i) => Math.max(1, Math.min(100, cpu * (0.6 + ((i * 37) % 11) / 13) + 8 * Math.sin(tick / (3 + (i % 5)) + i)))),
    gpu: Math.min(100, gpu),
    memUsed: mem,
    memCached: 18.2 * GB,
    memCommit: mem * 1.3,
    memCommitLimit: 72 * GB,
    memKernel: 1.4 * GB,
    memPagedPool: 0.9 * GB,
    memNonPagedPool: 0.5 * GB,
    memAvailable: info.memTotal - mem,
    memModified: 0.4 * GB,
    memFree: 2.1 * GB,
    memCompressed: 0.7 * GB,
    handles: 284_000,
    diskRead: disk * 0.7,
    diskWrite: disk * 0.3,
    diskBusy: Math.min(100, disk / MB / 6),
    netDown: net,
    netUp: net * 0.015,
    gpus: [
      { id: 'a', name: 'NVIDIA GeForce RTX 4070 SUPER', usage: Math.min(100, gpu), memUsed: (8.4 + 0.2 * Math.sin(tick / 23)) * GB, memTotal: 12 * GB, memReserved: 200 * MB, sharedUsed: 0.4 * GB, sharedTotal: 31.8 * GB, engines: [{ name: '3D', usage: Math.min(100, gpu) }, { name: 'Copy', usage: 4 }, { name: 'Video encode', usage: 0 }, { name: 'Video decode', usage: 12 }, { name: 'Compute', usage: 6 }], driverVersion: '32.0.15.9100', driverDate: '02.12.2026', directx: '12 (feature level 12.2)', location: 'PCI bus 1, device 0, function 0', temp: 61, hotSpot: 82, memTemp: 78, watts: 288, fanRpm: 1240 },
      { id: 'b', name: 'AMD Radeon(TM) Graphics', usage: 3 + 2 * Math.sin(tick / 7), memUsed: 0.2 * GB, memTotal: 0.5 * GB, memReserved: 0, sharedUsed: 0.3 * GB, sharedTotal: 31.8 * GB, engines: [{ name: '3D', usage: 3 }], driverVersion: '32.0.32031.5009', driverDate: '13.12.2026', directx: '12 (feature level 12.2)', location: null, temp: 48, hotSpot: null, memTemp: null, watts: null, fanRpm: null },
    ],
    disks: [
      { id: '1', name: 'WD_BLACK SN850X 4000GB', letters: 'C:', size: 4e12, read: disk * 0.6, write: disk * 0.3, busy: Math.min(100, disk / MB / 6), responseMs: 0.2, kind: 'SSD (NVMe)', formatted: 3.9997e12, free: 6.02e11, system: true, pageFile: true, temp: 47 },
      { id: '0', name: 'ST14000NM0121', letters: 'D: F:', size: 14e12, read: disk * 0.1, write: 0, busy: 2, responseMs: 7.2, kind: 'HDD (SATA)', formatted: 14e12, free: 11.1e12, system: false, pageFile: false, temp: 39 },
      { id: '2', name: 'KINGSTON SNV2S2000G', letters: '', size: 2e12, read: 0, write: 0, busy: 0, responseMs: 0, kind: 'SSD (NVMe)', formatted: 0, free: 0, system: false, pageFile: false, temp: null },
    ],
    nets: [
      { id: 'e', name: 'Ethernet', hardware: 'Realtek Gaming 2.5GbE', down: net, up: net * 0.014, linkBps: 2.5e9, kind: 'Ethernet', ipv4: ['192.0.2.10'], ipv6: ['fe80::1234:5678:9abc:def0'], dnsName: null, wifiName: null, wifiBars: null },
      { id: 'w', name: 'Wi-Fi', hardware: 'Intel Wi-Fi 7', down: 0, up: net * 0.001, linkBps: 1.2e9, kind: 'Wi-Fi', ipv4: ['192.0.2.11'], ipv6: [], dnsName: 'home.example', wifiName: 'Home', wifiBars: 4 },
    ],
    processes: entries.length,
    threads,
    uptimeS: (timeMs - bootMs) / 1000,
  })
  if (history.length > LENGTH) history.shift()
}

const start = Date.now()
for (let i = LENGTH - 1; i >= 0; i--) step(start - i * 1000)

const snapshot = (): Snapshot => ({ totals: history[history.length - 1], procs: entries.map((e) => e.sample), helper })

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms))
const cancelled = new Set<string>()
const closed = new Map<string, Entry[]>()

let rules: Rule[] = [
  { id: 'a', on: true, type: 'alert', metric: 'gpuTemp', device: null, above: 85, seconds: 10 },
  { id: 'b', on: true, type: 'cap', exe: 'rust-analyzer.exe', name: 'rust-analyzer', percent: 20, when: { type: 'fullScreen' } },
  { id: 'c', on: false, type: 'leak' },
]
const ruleViews = (): RuleView[] => rules.map((rule) => ({ rule, state: { active: rule.on && rule.id === 'b', problem: null } }))

let settings: Settings = {
  keepRunning: true,
  startWithWindows: false,
  history: true,
  historyDays: 7,
  virusTotalKey: true,
  version: '1.0.1',
}

const startup: StartupItem[] = [
  ['Steam', 'Valve Corporation', 'userRun', true],
  ['Discord', 'Discord Inc.', 'userRun', true],
  ['RGB Control Service', 'Lumen Labs', 'machineRun', true],
  ['Surge', null, 'userRun', true],
  ['Old Updater', null, 'machineRun32', false],
].map(([name, company, place, on]) => ({
  entry: { place, key: name } as StartupItem['entry'],
  name: name as string,
  company: company as string | null,
  path: name === 'Old Updater' ? null : `C:\\Apps\\${name}.exe`,
  missing: name === 'Old Updater',
  on: on as boolean,
  needsHelper: place !== 'userRun',
}))

function pastRange(from: number, to: number, points: number): HistoryRange {
  const lane = (kind: Lane['kind'], device: string | null, base: number, swing: number): Lane => ({
    id: `${kind}-${device}`,
    kind,
    device,
    values: Array.from({ length: points }, (_, i) => {
      const x = i / points
      if (x < 0.08) return null
      const spike = x > 0.5 && x < 0.58 ? 1 : 0
      return Math.max(0, base + swing * (Math.sin(i / 9) * 0.4 + Math.sin(i / 2.3) * 0.2 + spike))
    }),
  })
  return {
    from,
    to,
    oldest: from + (to - from) * 0.08,
    lanes: [
      lane('cpu', null, 40, 45),
      lane('cpuTemp', null, 65, 18),
      lane('mem', null, 30 * GB, 4 * GB),
      lane('gpu', 'NVIDIA GeForce RTX 4070 SUPER', 70, 20),
      lane('gpuTemp', 'NVIDIA GeForce RTX 4070 SUPER', 60, 8),
      lane('disk', 'C:', 40 * MB, 60 * MB),
      lane('diskTemp', 'C:', 45, 4),
      lane('disk', 'D: F:', 4 * MB, 9 * MB),
      lane('net', 'Ethernet', 8 * MB, 6 * MB),
    ],
  }
}

export const mockBackend: Backend = {
  bootstrap: async (): Promise<Bootstrap> => ({ info, history: history.slice(), snapshot: snapshot() }),
  processHistory: async (id) => entries.find((e) => e.sample.id === id)?.history.slice() ?? [],
  onSnapshot: async (handler) => {
    const timer = window.setInterval(() => {
      if (tick % 9 === 0) {
        entries.splice(entries.length - 1 - (tick % 5), 1)
        entries.push(filler(tick))
      }
      step(Date.now())
      handler(snapshot())
    }, 1000)
    return () => window.clearInterval(timer)
  },
  ready: async () => {},
  minimize: async () => {},
  toggleMaximize: async () => {},
  close: async () => {},
  quit: async (ids, ask, onUpdate) => {
    const targets = entries.filter((e) => ids.includes(e.sample.id))
    const { kind, hasWindow } = targets[0].sample
    if (kind === 'protected' || kind === 'critical') return { result: 'refused', why: { reason: kind } }
    const send = async (update: QuitUpdate, ms: number) => {
      onUpdate(update)
      await wait(ms)
    }
    if (ask && hasWindow) await send({ step: 'ask', progress: 'working' }, 200)
    if (kind === 'system') {
      await send({ step: 'end', progress: 'working' }, 700)
      onUpdate({ step: 'end', progress: 'denied' })
      if (!helper) return { result: 'needsHelper' }
      await send({ step: 'admin', progress: 'working' }, 700)
      onUpdate({ step: 'admin', progress: 'done' })
    }
    if (cancelled.delete(ids[0])) return { result: 'cancelled' }
    for (const target of targets) entries.splice(entries.indexOf(target), 1)
    closed.set(ids[0], targets)
    return { result: 'closed', again: ids[0] }
  },
  cancelQuit: async (id) => void cancelled.add(id),
  openAgain: async (id) => void entries.push(...(closed.get(id) ?? [])),
  suspend: async (ids, on) => {
    for (const e of entries) if (ids.includes(e.sample.id)) e.sample = { ...e.sample, suspended: on }
  },
  restartServices: () => wait(600).then(() => {}),
  helperState: async () => ({ service: helper ? 'running' : 'missing', connected: helper, status: helper ? { ...status } : null }),
  installHelper: async () => {
    helper = true
    return { service: 'running', connected: true, status: { ...status } }
  },
  replaceTaskManager: async (on) => ({ ...Object.assign(status, { replacesTaskManager: on }) }),
  cpuTemperature: async (on) => ({ ...Object.assign(status, { cpuSensor: on ? 'on' : 'off' }) }),
  openTaskManager: async () => {},
  clearCache: async () => {},
  stopLinux: async () => {},
  showFile: async () => {},
  icon: async (path) => {
    if (path.includes('node.exe') || path.includes('null')) return null
    const name = path.split('\\').pop() ?? path
    const hue = [...name].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 360, 7)
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><rect width="40" height="40" rx="9" fill="hsl(${hue} 55% 45%)"/><text x="20" y="28" font-family="sans-serif" font-size="22" font-weight="700" text-anchor="middle" fill="#fff">${name[0].toUpperCase()}</text></svg>`
    return `data:image/svg+xml,${encodeURIComponent(svg)}`
  },
  signatureOf: async (id) => {
    const company = entries.find((e) => e.sample.id === id)?.sample.company
    return company ? { state: 'valid', by: company } : { state: 'missing' }
  },
  virusCheck: async () => {
    await wait(700)
    return { how: 'verdict', verdict: { state: 'known', flagged: 3, total: 72, hash: 'a'.repeat(64) } }
  },
  openLink: async () => {},
  sensors: async () => {
    const now = history[history.length - 1]
    return now.gpus.flatMap((g) => (g.temp === null ? [] : [{ part: 'gpu' as const, group: g.name, name: 'Temperature', unit: 'celsius' as const, now: g.temp, low: 38, high: 64 }]))
  },
  historyRange: async (from, to, points) => pastRange(from, to, points),
  historyAt: async (time) => ({
    timeMs: time,
    cpu: 62,
    mem: 31 * GB,
    apps: templates.slice(0, 7).map((x) => ({ name: x.name, count: x.count, cpu: x.cpu, gpu: x.gpu, mem: x.mem, disk: x.disk, net: null })),
  }),
  clearHistory: async () => {},
  rules: async () => ruleViews(),
  saveRules: async (next) => {
    rules = next
    return ruleViews()
  },
  startupItems: async () => startup.map((i) => ({ ...i })),
  startupImpact: async () => [
    { path: 'C:\\Apps\\Steam.exe', cpuMs: 3100, disk: 90 * MB },
    { path: 'C:\\Apps\\Surge.exe', cpuMs: 120, disk: 90 * 1024 },
  ],
  switchStartup: async (entry, on) => {
    for (const item of startup) if (item.entry.key === entry.key) item.on = on
  },
  settings: async () => settings,
  changeSetting: async ({ what, value }) => {
    settings = { ...settings, [what]: what === 'virusTotalKey' ? value !== '' : value }
    return settings
  },
}
