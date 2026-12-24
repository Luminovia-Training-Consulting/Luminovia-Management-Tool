import { onScopeDispose, ref } from 'vue'

/** Manage a reactive object URL whose previous value is revoked on replace and scope disposal. */
export function useObjectUrl() {
  const url = ref('')

  function revoke() {
    if (!url.value) return
    URL.revokeObjectURL(url.value)
    url.value = ''
  }

  function set(blob: Blob | MediaSource | null | undefined) {
    revoke()
    if (blob) url.value = URL.createObjectURL(blob)
    return url.value
  }

  onScopeDispose(revoke)
  return { url, set, revoke }
}
