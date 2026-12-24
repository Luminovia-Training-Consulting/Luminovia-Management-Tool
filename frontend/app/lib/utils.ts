import { clsx, type ClassValue } from 'clsx'
export function cn(...values: ClassValue[]) {
  return clsx(values)
}

export function fold(value: string): string {
  return value.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replaceAll('ß', 'ss')
}
