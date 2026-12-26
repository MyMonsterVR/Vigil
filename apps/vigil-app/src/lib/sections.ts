import type { Group } from './groups'

export const SECTIONS = ['apps', 'background', 'windows'] as const
export type Section = (typeof SECTIONS)[number]

export const SECTION_NAME: Record<Section, string> = {
  apps: 'Apps',
  background: 'Background processes',
  windows: 'Windows processes',
}

export function sectionOf({ hasWindow, root }: Group): Section {
  if (hasWindow) return 'apps'
  if (root.kind === 'critical') return 'windows'
  if (!root.path) return root.kind === 'user' ? 'background' : 'windows'
  const fromWindows = /^[a-z]:\\windows\\/i.test(root.path)
  return fromWindows && (!root.company || root.company.startsWith('Microsoft')) ? 'windows' : 'background'
}
