import { onScopeDispose, toValue, watchEffect, type MaybeRefOrGetter } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'

const DEFAULT_MESSAGE = 'Es gibt ungespeicherte Änderungen. Möchten Sie diese Seite wirklich verlassen?'

export function useDirtyGuard(isDirty: MaybeRefOrGetter<boolean>, message: string = DEFAULT_MESSAGE): void {
  const onBeforeUnload = (event: BeforeUnloadEvent): void => {
    if (!toValue(isDirty)) return
    event.preventDefault()
    event.returnValue = ''
  }

  let listening = false
  const detach = (): void => {
    if (!listening || typeof window === 'undefined') return
    window.removeEventListener('beforeunload', onBeforeUnload)
    listening = false
  }

  if (typeof window !== 'undefined') {
    watchEffect(() => {
      if (toValue(isDirty)) {
        if (!listening) {
          window.addEventListener('beforeunload', onBeforeUnload)
          listening = true
        }
      } else {
        detach()
      }
    })
  }

  onBeforeRouteLeave(() => {
    if (!toValue(isDirty)) return true
    if (typeof window === 'undefined' || typeof window.confirm !== 'function') return true
    return window.confirm(message)
  })

  onScopeDispose(() => {
    detach()
  })
}
