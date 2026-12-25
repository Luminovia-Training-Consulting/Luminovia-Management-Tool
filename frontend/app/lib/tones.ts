/** Colour palette tones shared by cards, hero headers, feature accents, and calendars (see `tone-*` utilities in main.css). */
export type Tone = 'peach' | 'mint' | 'yellow' | 'pink' | 'lilac' | 'blue' | 'sky' | 'slate'

/** Accent subset shared by rotating card, course, readiness, job, and calendar palettes. */
export type AccentTone = Exclude<Tone, 'sky' | 'slate'>

export interface ToneStyle {
  /** Tone utility class setting `--tone`. */
  selector: string
  /** Coloured top border (combine with `border-t-4` or `border-t-[3px]`). */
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
  /** Solid dot indicator colour for calendars. */
  dot: string
  /** Solid border colour for calendars. */
  border: string
  /** Calendar event chip style with tinted background and left accent border. */
  calendarChip: string
}

/** Literal class names keep every Tailwind utility statically discoverable across themes. */
export const tonePalette: Readonly<Record<Tone, ToneStyle>> = {
  peach: {
    selector: 'tone-peach',
    top: 'border-t-calendar-peach',
    wash: 'from-calendar-peach/10',
    chip: 'bg-calendar-peach/15 text-calendar-peach',
    ink: 'text-calendar-peach',
    stroke: 'stroke-calendar-peach',
    rail: 'border-l-calendar-peach',
    dot: 'bg-calendar-peach',
    border: 'border-calendar-peach',
    calendarChip: 'border-l-calendar-peach bg-calendar-peach/15',
  },
  mint: {
    selector: 'tone-mint',
    top: 'border-t-calendar-mint',
    wash: 'from-calendar-mint/10',
    chip: 'bg-calendar-mint/15 text-calendar-mint',
    ink: 'text-calendar-mint',
    stroke: 'stroke-calendar-mint',
    rail: 'border-l-calendar-mint',
    dot: 'bg-calendar-mint',
    border: 'border-calendar-mint',
    calendarChip: 'border-l-calendar-mint bg-calendar-mint/15',
  },
  yellow: {
    selector: 'tone-yellow',
    top: 'border-t-calendar-yellow',
    wash: 'from-calendar-yellow/10',
    chip: 'bg-calendar-yellow/15 text-calendar-yellow',
    ink: 'text-calendar-yellow',
    stroke: 'stroke-calendar-yellow',
    rail: 'border-l-calendar-yellow',
    dot: 'bg-calendar-yellow',
    border: 'border-calendar-yellow',
    calendarChip: 'border-l-calendar-yellow bg-calendar-yellow/15',
  },
  pink: {
    selector: 'tone-pink',
    top: 'border-t-calendar-pink',
    wash: 'from-calendar-pink/10',
    chip: 'bg-calendar-pink/15 text-calendar-pink',
    ink: 'text-calendar-pink',
    stroke: 'stroke-calendar-pink',
    rail: 'border-l-calendar-pink',
    dot: 'bg-calendar-pink',
    border: 'border-calendar-pink',
    calendarChip: 'border-l-calendar-pink bg-calendar-pink/15',
  },
  lilac: {
    selector: 'tone-lilac',
    top: 'border-t-calendar-lilac',
    wash: 'from-calendar-lilac/10',
    chip: 'bg-calendar-lilac/15 text-calendar-lilac',
    ink: 'text-calendar-lilac',
    stroke: 'stroke-calendar-lilac',
    rail: 'border-l-calendar-lilac',
    dot: 'bg-calendar-lilac',
    border: 'border-calendar-lilac',
    calendarChip: 'border-l-calendar-lilac bg-calendar-lilac/15',
  },
  blue: {
    selector: 'tone-blue',
    top: 'border-t-primary',
    wash: 'from-primary/10',
    chip: 'bg-primary/15 text-primary',
    ink: 'text-primary',
    stroke: 'stroke-primary',
    rail: 'border-l-primary',
    dot: 'bg-primary',
    border: 'border-primary',
    calendarChip: 'border-l-primary bg-primary/15',
  },
  sky: {
    selector: 'tone-sky',
    top: 'border-t-calendar',
    wash: 'from-calendar/10',
    chip: 'bg-calendar/15 text-calendar',
    ink: 'text-calendar',
    stroke: 'stroke-calendar',
    rail: 'border-l-calendar',
    dot: 'bg-calendar',
    border: 'border-calendar',
    calendarChip: 'border-l-calendar bg-calendar/15',
  },
  slate: {
    selector: 'tone-slate',
    top: 'border-t-calendar-slate',
    wash: 'from-calendar-slate/10',
    chip: 'bg-calendar-slate/15 text-calendar-slate',
    ink: 'text-calendar-slate',
    stroke: 'stroke-calendar-slate',
    rail: 'border-l-calendar-slate',
    dot: 'bg-calendar-slate',
    border: 'border-calendar-slate',
    calendarChip: 'border-l-calendar-slate bg-calendar-slate/15',
  },
}

/** Literal class names keep the utilities discoverable for Tailwind's source scan. */
export const toneClass: Readonly<Record<Tone, string>> = {
  peach: tonePalette.peach.selector,
  mint: tonePalette.mint.selector,
  yellow: tonePalette.yellow.selector,
  pink: tonePalette.pink.selector,
  lilac: tonePalette.lilac.selector,
  blue: tonePalette.blue.selector,
  sky: tonePalette.sky.selector,
  slate: tonePalette.slate.selector,
}

/** Rotating order used for lists of accent cards, feature items, and navigation groups. */
export const toneCycle: readonly AccentTone[] = ['peach', 'mint', 'yellow', 'pink', 'lilac', 'blue']

export function toneAt(index: number): AccentTone {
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
