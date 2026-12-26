import type { Refusal } from '../ipc/types'

const REASONS: Record<Exclude<Refusal['reason'], 'failed'>, string> = {
  gone: 'It has already closed.',
  protected: 'Windows protects it, so not even an administrator can change it.',
  critical: 'Windows needs it to keep running.',
  wouldFreeze: 'Suspending it would freeze your screen.',
  own: 'It is part of Vigil.',
  accessDenied: 'Windows denied access.',
}

const isRefusal = (value: unknown): value is Refusal => typeof value === 'object' && value !== null && 'reason' in value

const sentence = (text: string) => (/[.!?]$/.test(text) ? text : `${text}.`)

export function problemText(error: unknown) {
  if (isRefusal(error)) return error.reason === 'failed' ? sentence(error.message) : REASONS[error.reason]
  if (error instanceof Error) return sentence(error.message)
  return sentence(String(error))
}
