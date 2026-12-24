import { onScopeDispose, ref } from 'vue'

/** Copy text to the clipboard with transient confirmation state and safe timer cleanup. */
export function useClipboardCopy(resetMs = 2000) {
  const copiedKey = ref<string | null>(null)
  let timer: ReturnType<typeof setTimeout> | undefined

  function clear() {
    if (timer !== undefined) {
      clearTimeout(timer)
      timer = undefined
    }
    copiedKey.value = null
  }

  async function copy(text: string, key = 'default'): Promise<boolean> {
    if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) return false
    try {
      await navigator.clipboard.writeText(text)
      clear()
      copiedKey.value = key
      if (resetMs > 0) {
        timer = setTimeout(() => {
          copiedKey.value = null
          timer = undefined
        }, resetMs)
      }
      return true
    } catch {
      return false
    }
  }

  onScopeDispose(clear)
  return { copiedKey, copy, clear }
}
