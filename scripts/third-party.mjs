import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = dirname(dirname(fileURLToPath(import.meta.url)))
const app = join(root, 'apps/vigil-app')

const licenseFiles = (dir) =>
  readdirSync(dir)
    .filter((name) => /^(licen[cs]e|copying|notice|unlicense)/i.test(name) && !/\.(js|ts|rs)$/i.test(name))
    .sort()
    .flatMap((name) => {
      try {
        return [readFileSync(join(dir, name), 'utf8').replace(/\r\n/g, '\n').trim()]
      } catch {
        return []
      }
    })

const metadata = JSON.parse(
  execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc'], {
    cwd: root,
    maxBuffer: 256 * 1024 * 1024,
  }),
)
const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]))
const used = new Set()
const queue = [...metadata.workspace_members]
while (queue.length) {
  const id = queue.pop()
  if (used.has(id)) continue
  used.add(id)
  for (const dep of nodes.get(id).deps) if (dep.dep_kinds.some((kind) => kind.kind === null)) queue.push(dep.pkg)
}
const crates = metadata.packages
  .filter((p) => used.has(p.id) && p.source)
  .map((p) => ({ name: p.name, version: p.version, license: p.license, url: p.repository, texts: licenseFiles(dirname(p.manifest_path)) }))

const lock = JSON.parse(readFileSync(join(app, 'package-lock.json'), 'utf8'))
const modules = Object.entries(lock.packages)
  .filter(([path, p]) => path && !p.dev && !p.optional && !p.peer && existsSync(join(app, path)))
  .map(([path, p]) => ({ name: path.replace(/^.*node_modules\//, ''), version: p.version, license: p.license, url: null, texts: licenseFiles(join(app, path)) }))

const all = [...crates, ...modules].sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.version < b.version ? -1 : 1))
const byText = new Map()
for (const item of all) for (const text of item.texts) byText.set(text, [...(byText.get(text) ?? []), `${item.name} ${item.version}`])

const line = '-'.repeat(80)
writeFileSync(
  join(root, 'THIRD-PARTY.txt'),
  [
    'Vigil includes the open source software below. Made by scripts/third-party.mjs.',
    'The CPU sensor modules come from PawnIO.Modules (LGPL-2.1), see PawnIO-LICENSE.txt.',
    '',
    ...all.map((p) => `${p.name} ${p.version}, ${p.license}${p.url ? `, ${p.url}` : ''}`),
    ...[...byText].map(([text, names]) => `\n${line}\n${names.join(', ')}\n${line}\n\n${text}`),
    '',
  ].join('\n'),
)
console.log(`${all.length} packages, ${byText.size} license texts, without a license file: ${all.filter((p) => !p.texts.length).map((p) => p.name).join(', ') || 'none'}`)
