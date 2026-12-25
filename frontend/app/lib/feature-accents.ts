import { toneCycle, tonePalette, type AccentTone } from './tones'

/**
 * Deterministic colour accents for course, readiness, job and template cards.
 * Class strings come from the shared semantic `tonePalette` so Tailwind scans them statically.
 */
export type FeatureAccentTone = AccentTone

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

function toFeatureAccent(tone: FeatureAccentTone): FeatureAccent {
  const entry = tonePalette[tone]
  return {
    tone,
    top: entry.top,
    wash: entry.wash,
    chip: entry.chip,
    ink: entry.ink,
    stroke: entry.stroke,
    rail: entry.rail,
  }
}

const palette: Record<FeatureAccentTone, FeatureAccent> = {
  mint: toFeatureAccent('mint'),
  peach: toFeatureAccent('peach'),
  yellow: toFeatureAccent('yellow'),
  lilac: toFeatureAccent('lilac'),
  pink: toFeatureAccent('pink'),
  blue: toFeatureAccent('blue'),
}

export const featureAccentOrder: readonly FeatureAccentTone[] = toneCycle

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
