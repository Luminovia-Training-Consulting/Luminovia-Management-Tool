import { useNuxtApp, useRuntimeConfig } from '#app'
import { computed, effectScope, onScopeDispose, readonly, ref, watch } from 'vue'
import { useInstallation } from '~/composables/useInstallation'
import { useObjectUrl } from '~/composables/useObjectUrl'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { hasAdminAccess } from '~/lib/navigation'
import { hasProfileDocuments } from '~/lib/profile'
import { avatarVersion, readAvatar } from '~/lib/profile-avatar'
import {
  invalidatePortalQueriesForUser,
  peekPortalQuery,
  portalBootstrapKey,
  portalDomainKey,
  registerPortalCacheClearHook,
  swrPortalQuery,
} from '~/lib/query-client'
import { accessDenied } from '~/lib/scoped-rpc'

const AVATAR_CACHE_PREFIX = 'profile-avatar'
const AVATAR_TTL_MS = 5 * 60_000

interface CachedAvatar {
  versionId: string | null
  blob: Blob | null
}

function createProfileAvatarState() {
  const client = usePortal()
  const config = useRuntimeConfig().public
  const { authenticated, session, permissions } = usePortalAuth()
  const { capabilities } = useInstallation()
  const { roles, loaded: rolesLoaded } = useSessionRoles(() =>
    Boolean(authenticated.value && capabilities.value && !capabilities.value.academy),
  )
  const isOperational = computed(
    () => hasAdminAccess(permissions.value) || (rolesLoaded.value && hasProfileDocuments(roles.value)),
  )
  const objectUrl = useObjectUrl()
  const versionId = ref<string | null | undefined>(undefined)
  const loading = ref(false)
  const error = ref(false)

  let activeUserId = ''
  let activeController: AbortController | undefined
  let epoch = 0

  function abortInflight() {
    activeController?.abort()
    activeController = undefined
  }

  function clearDisplay() {
    versionId.value = undefined
    objectUrl.revoke()
    loading.value = false
    error.value = false
  }

  function reset() {
    epoch++
    abortInflight()
    activeUserId = ''
    clearDisplay()
  }

  function apply(userId: string, nextVersionId: string | null, blob: Blob | null) {
    if (session.value?.user.id !== userId) return
    activeUserId = userId
    versionId.value = nextVersionId
    objectUrl.set(nextVersionId && blob ? blob : null)
    error.value = false
  }

  function setAvatar(nextVersionId: string | null, blob: Blob | null = null, userId?: string) {
    const targetUserId = userId ?? session.value?.user.id ?? activeUserId
    if (!targetUserId) return
    epoch++
    abortInflight()
    invalidatePortalQueriesForUser(targetUserId, AVATAR_CACHE_PREFIX)
    if (session.value?.user.id === targetUserId) {
      activeUserId = targetUserId
      versionId.value = nextVersionId
      objectUrl.set(nextVersionId && blob ? blob : null)
      loading.value = false
      error.value = false
    }
  }

  function invalidate(userId?: string) {
    const targetUserId = userId ?? session.value?.user.id ?? activeUserId
    epoch++
    abortInflight()
    if (targetUserId) invalidatePortalQueriesForUser(targetUserId, AVATAR_CACHE_PREFIX)
    if (!userId || session.value?.user.id === targetUserId) {
      clearDisplay()
    }
  }

  async function refresh(force = false): Promise<void> {
    const actor = session.value
    const userId = actor?.user.id
    if (
      !client ||
      !authenticated.value ||
      !actor ||
      !userId ||
      !capabilities.value ||
      capabilities.value.academy ||
      !isOperational.value
    ) {
      return
    }
    if (typeof navigator !== 'undefined' && navigator.onLine === false) return

    const cacheKey = portalDomainKey(userId, AVATAR_CACHE_PREFIX)
    if (force) {
      invalidatePortalQueriesForUser(userId, AVATAR_CACHE_PREFIX)
    } else {
      const cached = peekPortalQuery<CachedAvatar>(cacheKey)
      if (cached && activeUserId !== userId) {
        apply(userId, cached.versionId, cached.blob)
      }
    }

    abortInflight()
    const controller = new AbortController()
    activeController = controller
    const currentEpoch = ++epoch
    const hadDisplay = versionId.value !== undefined && activeUserId === userId
    if (!hadDisplay) loading.value = true
    error.value = false

    const load = async (signal: AbortSignal): Promise<CachedAvatar> => {
      const current = session.value
      if (!current || current.user.id !== userId) {
        throw new Error('session_changed')
      }
      const ctx = {
        client,
        session: current,
        permissions: permissions.value,
        signal,
        retry: 'read' as const,
      }
      const seeded = !force
        ? peekPortalQuery<{ version_id: string; updated_at: string } | null>(
            portalBootstrapKey(userId, 'profile_avatar'),
          )
        : undefined
      const nextVersion = seeded !== undefined ? (seeded?.version_id ?? null) : await avatarVersion(ctx)
      if (!nextVersion) return { versionId: null, blob: null }
      const blob = await readAvatar(ctx, config, nextVersion)
      return { versionId: nextVersion, blob }
    }

    try {
      const result = await swrPortalQuery<CachedAvatar>(
        cacheKey,
        AVATAR_TTL_MS,
        load,
        (fresh) => {
          if (currentEpoch !== epoch || session.value?.user.id !== userId) return
          apply(userId, fresh.versionId, fresh.blob)
        },
        controller.signal,
      )
      if (controller.signal.aborted || currentEpoch !== epoch || session.value?.user.id !== userId) return
      apply(userId, result.versionId, result.blob)
    } catch (reason) {
      if (controller.signal.aborted || currentEpoch !== epoch || session.value?.user.id !== userId) return
      if (accessDenied(reason)) {
        invalidatePortalQueriesForUser(userId, AVATAR_CACHE_PREFIX)
        clearDisplay()
      } else {
        error.value = true
      }
    } finally {
      if (activeController === controller) {
        activeController = undefined
        loading.value = false
      }
    }
  }

  const unregisterClear = registerPortalCacheClearHook(reset)

  watch(
    [
      authenticated,
      () => session.value?.user.id ?? '',
      () => capabilities.value?.academy,
      isOperational,
      rolesLoaded,
    ],
    ([isAuthenticated, userId, academy, operational, loaded]) => {
      if (!isAuthenticated || !userId) {
        reset()
        return
      }
      if (academy === true || (loaded && !operational)) {
        abortInflight()
        clearDisplay()
        return
      }
      if (academy !== false || !operational) return
      if (activeUserId && activeUserId !== userId) {
        abortInflight()
        clearDisplay()
      }
      if (activeUserId === userId && versionId.value !== undefined) return
      void refresh()
    },
    { immediate: true, flush: 'sync' },
  )

  onScopeDispose(() => {
    unregisterClear()
    reset()
  })

  return {
    url: readonly(objectUrl.url),
    versionId: readonly(versionId),
    loading: readonly(loading),
    error: readonly(error),
    refresh,
    setAvatar,
    invalidate,
  }
}

type Runtime = { refs: number; value: ReturnType<typeof createProfileAvatarState>; stop: () => void }
const instances = new WeakMap<object, Runtime>()

/** Share the signed-in portal user's avatar URL across the header menu and profile editor. */
export function useProfileAvatar() {
  const app = useNuxtApp()
  let instance = instances.get(app)
  if (!instance) {
    const scope = effectScope(true)
    const value = scope.run(createProfileAvatarState)!
    instance = { refs: 0, value, stop: () => scope.stop() }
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
  return shared.value
}
