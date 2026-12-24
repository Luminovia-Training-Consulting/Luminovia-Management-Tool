import { useNuxtApp } from '#app'
import { effectScope, onScopeDispose } from 'vue'
import { useCourseQuery } from './useCourseQuery'
import { useInstallation } from './useInstallation'
import { readAcademyAdmin } from '~/lib/academy-admin'

function authority() {
  const { capabilities } = useInstallation()
  const { value, status, reload } = useCourseQuery(
    () => (capabilities.value?.academy ? capabilities.value.edition + ':' + capabilities.value.writable : ''),
    (ctx) => readAcademyAdmin(ctx, capabilities.value),
    { cacheKey: 'academy:authority' },
  )
  return { directory: value, status, reload }
}
type Cache = { refs: number; stop: () => void; state: ReturnType<typeof authority> }
const instances = new WeakMap<object, Cache>()
/** Share a single actor-scoped authority query with the shell. No persisted directory. */
export function useAcademyAuthority() {
  const app = useNuxtApp()
  let instance = instances.get(app)
  if (!instance) {
    const scope = effectScope(true)
    instance = { refs: 0, stop: () => scope.stop(), state: scope.run(authority)! }
    instances.set(app, instance)
  }
  const shared = instance
  shared.refs++
  onScopeDispose(() => {
    if (--shared.refs === 0) {
      shared.stop()
      instances.delete(app)
    }
  })
  return shared.state
}
