// Shared bits for the Tasks screen: step kinds, suggestions, times.

import type { Step, StepKind, Task } from './api'

export const KINDS: { id: StepKind; label: string; icon: string }[] = [
  { id: 'work', label: 'Work', icon: '⌨' },
  { id: 'waiting', label: 'Waiting', icon: '⏳' },
  { id: 'testing', label: 'Testing', icon: '🧪' },
  { id: 'issue', label: 'Issue', icon: '⚠' },
]

export const kindLabel = (k: StepKind) => KINDS.find((x) => x.id === k)?.label ?? k

/** Step names to pick from, per kind. */
export const SUGGEST: Record<StepKind, string[]> = {
  work: ['Coding', 'Design', 'Fixing', 'Writing docs', 'Research'],
  waiting: ['Waiting for deployment', 'Waiting for review', 'Waiting for reply', 'Waiting for approval'],
  testing: ['Testing', 'QA', 'UAT'],
  issue: ['Bug found', 'Changes requested', 'Rejected'],
}

/** A good guess at what comes after `prev`. */
export function nextGuess(prev: Step | undefined): StepKind {
  if (!prev) return 'work'
  switch (prev.kind) {
    case 'work':
      return 'waiting'
    case 'waiting':
      return 'testing'
    case 'testing':
      return 'issue'
    case 'issue':
      return 'work'
  }
}

export const current = (t: Task) => [...t.steps].reverse().find((s) => s.ended_at === null)

/** "12m", "5h", "3d". */
export function age(ms: number): string {
  const m = Math.max(0, Math.floor(ms / 60_000))
  if (m < 1) return 'just now'
  if (m < 60) return `${m}m`
  if (m < 48 * 60) {
    const h = Math.floor(m / 60)
    const rest = m % 60
    return h < 10 && rest ? `${h}h ${rest}m` : `${h}h`
  }
  return `${Math.floor(m / (24 * 60))}d`
}

export function stepLength(s: Step, now: number): number {
  return (s.ended_at ?? now) - s.started_at
}

export function shortDate(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
}

/** "Thu 09:00", "today 15:30", "tomorrow 09:00". */
export function when(ms: number): string {
  const d = new Date(ms)
  const t = d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime()
  const diff = Math.round((day(d) - day(new Date())) / 86_400_000)
  if (diff === 0) return `today ${t}`
  if (diff === 1) return `tomorrow ${t}`
  if (diff > 1 && diff < 7) return `${d.toLocaleDateString(undefined, { weekday: 'short' })} ${t}`
  return `${shortDate(ms)} ${t}`
}

/** `days` from today at `hour`:00 local. */
export function dayAt(days: number, hour = 9): number {
  const d = new Date()
  d.setDate(d.getDate() + days)
  d.setHours(hour, 0, 0, 0)
  return d.getTime()
}

export const REMIND_PRESETS: { label: string; at: () => number }[] = [
  { label: 'In 3h', at: () => Date.now() + 3 * 3_600_000 },
  { label: 'Tomorrow', at: () => dayAt(1) },
  { label: 'In 2 days', at: () => dayAt(2) },
  { label: 'Next week', at: () => dayAt(7) },
]

/** Default follow-up for a waiting step. */
export const defaultFollowUp = () => dayAt(2)

/** `<input type="datetime-local">` value ↔ Unix ms. */
export function toLocalInput(ms: number): string {
  const d = new Date(ms - new Date(ms).getTimezoneOffset() * 60_000)
  return d.toISOString().slice(0, 16)
}
export function fromLocalInput(v: string): number | null {
  const t = new Date(v).getTime()
  return Number.isFinite(t) ? t : null
}

export function dateKey(d: Date): string {
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`
}
