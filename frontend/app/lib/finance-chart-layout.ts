/** Shared layout, axis, tick, and keyboard-navigation helpers for SVG finance charts. */
import {
  chartHeight,
  niceBounds,
  seriesMax,
  seriesMin,
  xAxisTickIndices,
  type ChartSeries,
} from '~/lib/finance-charts'

export type ChartAxis = {
  bounds: { min: number; max: number }
  span: number
  ticks: number[]
  zeroY: number
}

export type ChartTickSets = {
  desktop: Set<number>
  mobile: Set<number>
}

export function computeChartAxis(series: readonly ChartSeries[]): ChartAxis {
  const bounds = niceBounds(seriesMin(series), seriesMax(series))
  const span = Math.max(1e-9, bounds.max - bounds.min)
  const ticks = Array.from({ length: 5 }, (_, index) => bounds.max - (span / 4) * index)
  const zeroY = ((bounds.max - 0) / span) * chartHeight
  return { bounds, span, ticks, zeroY }
}

export function chartTickY(axis: ChartAxis, tick: number): number {
  return ((axis.bounds.max - tick) / axis.span) * chartHeight
}

export function buildTickSets(labelCount: number): ChartTickSets {
  return {
    desktop: new Set(xAxisTickIndices(labelCount, labelCount <= 6 ? labelCount : 6)),
    mobile: new Set(xAxisTickIndices(labelCount, labelCount <= 3 ? labelCount : 3)),
  }
}

export function formatReadoutValue(
  entry: ChartSeries,
  index: number,
  format: (value: number) => string,
): string {
  const value = entry.values[index]
  return typeof value === 'number' && Number.isFinite(value) ? format(value) : '–'
}

export function buildSlotAriaLabel(
  labels: readonly string[],
  series: readonly ChartSeries[],
  index: number,
  format: (value: number) => string,
): string {
  const details = series
    .map((entry) => `${entry.label} ${formatReadoutValue(entry, index, format)}`)
    .join(', ')
  return `${labels[index] ?? ''}: ${details}`
}

export function clampSteppedIndex(labelCount: number, current: number | null, delta: number): number | null {
  if (!labelCount) return null
  const base = current ?? (delta > 0 ? -1 : labelCount)
  return Math.min(labelCount - 1, Math.max(0, base + delta))
}
