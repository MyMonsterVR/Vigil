const PATHS = {
  overview: 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',
  processes: 'M4 6h16M4 12h16M4 18h16',
  pulse: 'M3 12h4l3-8 4 16 3-8h4',
  performance: 'M4 20V10M10 20V4M16 20v-8M21 20H3',
  history: 'M12 7v5l3 2M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18',
  sensors: 'M10 14V5a2 2 0 0 1 4 0v9a4 4 0 1 1-4 0',
  rules: 'M13 3 5 14h6l-1 7 8-11h-6z',
  startup: 'M12 3v8M6.5 7a8 8 0 1 0 11 0',
  settings: 'M4 7h10M18 7h2M4 17h2M10 17h10M16 5v4M8 15v4',
  shield: 'M12 3 5 6v5c0 5 3 8 7 10 4-2 7-5 7-10V6z',
  back: 'M15 6l-6 6 6 6',
  trash: 'M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13',
  app: 'M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2M4 9h16',
  min: 'M5 12h14',
  max: 'M6 6h12v12H6z',
  close: 'M6 6l12 12M18 6 6 18',
  chevron: 'M9 6l6 6-6 6',
}

export type IconName = keyof typeof PATHS

export function Icon({ name, size = 17 }: { name: IconName; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      style={{ flex: 'none' }}
    >
      <path d={PATHS[name]} />
    </svg>
  )
}
