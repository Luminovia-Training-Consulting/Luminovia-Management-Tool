/** Colour palette tones shared by cards, hero headers and navigation (see `tone-*` utilities in main.css). */
export type Tone = 'peach' | 'mint' | 'yellow' | 'pink' | 'lilac' | 'blue' | 'sky' | 'slate'

/** Literal class names keep the utilities discoverable for Tailwind's source scan. */
export const toneClass: Readonly<Record<Tone, string>> = {
  peach: 'tone-peach',
  mint: 'tone-mint',
  yellow: 'tone-yellow',
  pink: 'tone-pink',
  lilac: 'tone-lilac',
  blue: 'tone-blue',
  sky: 'tone-sky',
  slate: 'tone-slate',
}

/** Rotating order used for lists of accent cards and navigation groups. */
export const toneCycle: readonly Tone[] = ['peach', 'mint', 'yellow', 'pink', 'lilac', 'blue']

export function toneAt(index: number): Tone {
  return toneCycle[((index % toneCycle.length) + toneCycle.length) % toneCycle.length] ?? 'blue'
}

export type PortalCardSurface = 'default' | 'hero' | 'tinted' | 'tile'

export interface PortalCardOptions {
  /** Coloured top border in the given palette tone; also sets `--tone` for children (`text-tone`). */
  accent?: Tone | 'none'
  /** Surface treatment: plain card, diagonal hero wash, flat tint, or rich KPI tile wash. */
  surface?: PortalCardSurface
  /** Hover lift for clickable cards (links, navigation tiles). */
  interactive?: boolean
}

const cardSurfaces: Readonly<Record<PortalCardSurface, string>> = {
  default: 'bg-card',
  hero: 'surface-hero',
  tinted: 'surface-tone',
  tile: 'surface-tile',
}

/** Class helper for migrating `<Card>` to `<UCard :class="portalCardClass(...)">` uniformly. */
export function portalCardClass(options: PortalCardOptions = {}): string {
  const accent = options.accent ?? 'none'
  const surface = options.surface ?? 'default'
  return [
    cardSurfaces[surface],
    accent !== 'none' ? `${toneClass[accent]} border-t-[3px] border-t-tone` : '',
    options.interactive
      ? 'hover:-translate-y-0.5 hover:border-tone/50 hover:shadow-md focus-within:border-tone/60 motion-reduce:hover:translate-y-0'
      : '',
  ]
    .filter(Boolean)
    .join(' ')
}
