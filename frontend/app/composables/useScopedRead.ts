import { ref, shallowRef, watch, type Ref } from 'vue'
import { accessDenied, type ScopedRpc } from '~/lib/scoped-rpc'

// Keep only the selected record in memory. An older response cannot replace a
// new selection. Refresh private details while visible, including on tab return.
export function useScopedRead<T>(
  request: Readonly<Ref<ScopedRpc | undefined>>,
  key: () => string,
  read: (rpc: ScopedRpc, key: string) => Promise<T>,
  refreshMs = 0,
) {
  const value = shallowRef<T>()
  const state = ref<'loading' | 'unavailable' | 'denied'>('loading')
  const revision = ref(0)
  const reload = () => revision.value++
  watch(
    [request, key, revision],
    ([rpc, target], _, cleanup) => {
      value.value = undefined
      state.value = rpc ? 'loading' : 'denied'
      if (!rpc || !target) return
      let active = true,
        pending = false
      let timer: ReturnType<typeof setTimeout> | undefined
      async function load() {
        if (!active || !rpc || pending) return
        if (timer) clearTimeout(timer)
        pending = true
        try {
          const record = await read(rpc, target)
          if (!active) return
          value.value = record
          if (refreshMs && !document.hidden) timer = setTimeout(load, refreshMs)
        } catch (error) {
          if (!active) return
          value.value = undefined
          state.value = accessDenied(error) ? 'denied' : 'unavailable'
        } finally {
          pending = false
        }
      }
      function visibility() {
        if (timer) clearTimeout(timer)
        if (!document.hidden) void load()
      }
      if (refreshMs) document.addEventListener('visibilitychange', visibility)
      cleanup(() => {
        active = false
        if (timer) clearTimeout(timer)
        if (refreshMs) document.removeEventListener('visibilitychange', visibility)
      })
      void load()
    },
    { immediate: true, flush: 'sync' },
  )
  return { value, state, reload }
}
