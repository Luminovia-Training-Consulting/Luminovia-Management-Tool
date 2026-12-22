/**
 * Deterministic colour accents for course, readiness, job and template cards.
 * Class strings are spelled out in full so Tailwind can detect them statically.
 */
export type FeatureAccentTone = 'mint' | 'peach' | 'yellow' | 'lilac' | 'pink' | 'blue'

export interface FeatureAccent {
  tone: FeatureAccentTone
  /** Coloured top border for cards (combine with `border-t-4`). */
  top: string
  /** Soft gradient wash start colour (combine with `bg-linear-to-br … to-card`). */
  wash: string
  /** Tinted icon or chip background with matching ink. */
  chip: string
  /** Accent ink colour for small labels and icons. */
  ink: string
  /** SVG stroke colour for progress rings. */
  stroke: string
  /** Left rail colour for callouts (combine with `border-l-4`). */
  rail: string
}

const palette: Record<FeatureAccentTone, FeatureAccent> = {
  mint: {
    tone: 'mint',
    top: 'border-t-calendar-mint',
    wash: 'from-calendar-mint/10',
    chip: 'bg-calendar-mint/15 text-calendar-mint',
    ink: 'text-calendar-mint',
    stroke: 'stroke-calendar-mint',
    rail: 'border-l-calendar-mint',
  },
  peach: {
    tone: 'peach',
    top: 'border-t-calendar-peach',
    wash: 'from-calendar-peach/10',
    chip: 'bg-calendar-peach/15 text-calendar-peach',
    ink: 'text-calendar-peach',
    stroke: 'stroke-calendar-peach',
    rail: 'border-l-calendar-peach',
  },
  yellow: {
    tone: 'yellow',
    top: 'border-t-calendar-yellow',
    wash: 'from-calendar-yellow/10',
    chip: 'bg-calendar-yellow/15 text-calendar-yellow',
    ink: 'text-calendar-yellow',
    stroke: 'stroke-calendar-yellow',
    rail: 'border-l-calendar-yellow',
  },
  lilac: {
    tone: 'lilac',
    top: 'border-t-calendar-lilac',
    wash: 'from-calendar-lilac/10',
    chip: 'bg-calendar-lilac/15 text-calendar-lilac',
    ink: 'text-calendar-lilac',
    stroke: 'stroke-calendar-lilac',
    rail: 'border-l-calendar-lilac',
  },
  pink: {
    tone: 'pink',
    top: 'border-t-calendar-pink',
    wash: 'from-calendar-pink/10',
    chip: 'bg-calendar-pink/15 text-calendar-pink',
    ink: 'text-calendar-pink',
    stroke: 'stroke-calendar-pink',
    rail: 'border-l-calendar-pink',
  },
  blue: {
    tone: 'blue',
    top: 'border-t-primary',
    wash: 'from-primary/10',
    chip: 'bg-primary/15 text-primary',
    ink: 'text-primary',
    stroke: 'stroke-primary',
    rail: 'border-l-primary',
  },
}

export const featureAccentOrder: readonly FeatureAccentTone[] = [
  'mint',
  'peach',
  'yellow',
  'lilac',
  'pink',
  'blue',
]

function accentIndex(key: string | number): number {
  if (typeof key === 'number') return Math.abs(Math.trunc(key)) % featureAccentOrder.length
  let hash = 5381
  for (let index = 0; index < key.length; index++) hash = ((hash << 5) + hash + key.charCodeAt(index)) | 0
  return Math.abs(hash) % featureAccentOrder.length
}

/** Picks a stable accent for a list index, a record id or an explicit tone. */
export function featureAccent(key: string | number | FeatureAccentTone): FeatureAccent {
  if (typeof key === 'string' && key in palette) return palette[key as FeatureAccentTone]
  return palette[featureAccentOrder[accentIndex(key)] ?? 'blue']
}

/** Shared card surface: coloured top border and a subtle diagonal wash. */
export function accentCardClass(accent: FeatureAccent): string {
  return `border-t-4 ${accent.top} bg-linear-to-br ${accent.wash} via-card to-card`
}
