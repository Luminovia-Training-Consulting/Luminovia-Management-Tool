import { readonly, shallowRef } from 'vue'
import type { ToastVariant } from '~/components/ui/Toast.vue'

export interface ToastItem {
  id: number
  variant: ToastVariant
  title?: string
  message: string
}

export interface ToastOptions {
  title?: string
  message: string
  variant?: ToastVariant
  durationMs?: number
}

const MAX_TOASTS = 5
const DEFAULT_DURATION_MS = 4_000

const toasts = shallowRef<readonly ToastItem[]>([])
const timers = new Map<number, ReturnType<typeof setTimeout>>()
let nextId = 1

function dismiss(id: number): void {
  const timer = timers.get(id)
  if (timer !== undefined) {
    clearTimeout(timer)
    timers.delete(id)
  }
  toasts.value = toasts.value.filter((item) => item.id !== id)
}

function clear(): void {
  for (const timer of timers.values()) clearTimeout(timer)
  timers.clear()
  toasts.value = []
}

function show(options: ToastOptions): number {
  const id = nextId++
  const item: ToastItem = {
    id,
    variant: options.variant ?? 'info',
    title: options.title,
    message: options.message,
  }
  const current = [...toasts.value, item]
  if (current.length > MAX_TOASTS) {
    const dropped = current.slice(0, current.length - MAX_TOASTS)
    for (const old of dropped) {
      const oldTimer = timers.get(old.id)
      if (oldTimer !== undefined) {
        clearTimeout(oldTimer)
        timers.delete(old.id)
      }
    }
    toasts.value = current.slice(current.length - MAX_TOASTS)
  } else {
    toasts.value = current
  }
  const duration = options.durationMs ?? DEFAULT_DURATION_MS
  if (duration > 0) {
    timers.set(
      id,
      setTimeout(() => dismiss(id), duration),
    )
  }
  return id
}

export function useToast() {
  return {
    toasts: readonly(toasts),
    show,
    info: (message: string, title?: string, durationMs?: number) =>
      show({ message, title, variant: 'info', durationMs }),
    success: (message: string, title?: string, durationMs?: number) =>
      show({ message, title, variant: 'success', durationMs }),
    warning: (message: string, title?: string, durationMs?: number) =>
      show({ message, title, variant: 'warning', durationMs }),
    danger: (message: string, title?: string, durationMs?: number) =>
      show({ message, title, variant: 'danger', durationMs }),
    dismiss,
    clear,
  }
}
