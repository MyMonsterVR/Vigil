import { useState, type PointerEvent } from 'react'
import { HISTORY_LENGTH } from '../lib/series'
import './Chart.css'

interface Props {
  values: number[]
  max: number
  color: string
  label: string
  format: (v: number) => string
  height?: number
  fill?: number
  grid?: boolean
  still?: boolean
  className?: string
}

const LAST = HISTORY_LENGTH - 1

export function Chart({ values, max, color, label, format, height, fill = 0.16, grid, still, className = '' }: Props) {
  const [hover, setHover] = useState<number | null>(null)
  const offset = HISTORY_LENGTH - values.length
  const line = values
    .map((v, i) => `${i ? 'L' : 'M'}${i + offset} ${(98 - Math.min(1, v / max) * 94).toFixed(1)}`)
    .join('')
  const index = hover === null ? -1 : Math.round(hover * LAST)
  const value = index >= 0 ? values[index - offset] : undefined

  const move = (event: PointerEvent<HTMLSpanElement>) => {
    const box = event.currentTarget.getBoundingClientRect()
    setHover(Math.max(0, Math.min(1, (event.clientX - box.left) / box.width)))
  }

  return (
    <span className={`chart ${className}`} style={{ height }} onPointerMove={still ? undefined : move} onPointerLeave={() => setHover(null)}>
      <svg viewBox={`0 0 ${LAST} 100`} preserveAspectRatio="none" role="img" aria-label={label}>
        {grid && <path className="chart-grid" d={`M0 25H${LAST}M0 50H${LAST}M0 75H${LAST}`} />}
        {values.length > 0 && (
          <>
            <path d={`${line}L${LAST} 100L${offset} 100Z`} fill={color} fillOpacity={fill} />
            <path className="chart-line" d={line} stroke={color} />
          </>
        )}
      </svg>
      {hover !== null && value !== undefined && (
        <>
          <span className="chart-cursor" style={{ left: `${hover * 100}%` }} />
          <span className="chart-tip num" style={{ left: `${hover * 100}%`, transform: `translateX(-${hover * 100}%)` }}>
            {format(value)}
            {index >= LAST ? ', now' : `, ${LAST - index} s ago`}
          </span>
        </>
      )}
    </span>
  )
}
