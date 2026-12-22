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
