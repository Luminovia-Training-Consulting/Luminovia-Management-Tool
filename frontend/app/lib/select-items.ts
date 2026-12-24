export const EMPTY_SELECT_VALUE = '__empty__'

export interface PortalSelectItem {
  label: string
  value: string
  disabled?: boolean
}

export function toSelectValue(value: string | null | undefined): string {
  return !value ? EMPTY_SELECT_VALUE : value
}

export function fromSelectValue(value: unknown): string {
  const normalized = typeof value === 'string' ? value : ''
  return normalized === EMPTY_SELECT_VALUE ? '' : normalized
}

export function selectItem(label: string, value: string, disabled = false): PortalSelectItem {
  return {
    label,
    value: toSelectValue(value),
    ...(disabled ? { disabled: true } : {}),
  }
}
