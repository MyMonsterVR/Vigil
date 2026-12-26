export type Resource = 'cpu' | 'gpu' | 'mem' | 'disk' | 'net'

export const RESOURCES: readonly Resource[] = ['cpu', 'gpu', 'mem', 'disk', 'net']

export const RC: Record<Resource, { name: string; color: string }> = {
  cpu: { name: 'CPU', color: '#338ced' },
  gpu: { name: 'GPU', color: '#e76624' },
  mem: { name: 'Memory', color: '#00a888' },
  disk: { name: 'Disk', color: '#d28e05' },
  net: { name: 'Network', color: '#e24d8b' },
}
