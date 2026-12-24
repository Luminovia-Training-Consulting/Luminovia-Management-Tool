<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { useRoute } from '#app'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import {
  activeAdmin,
  adminFailure,
  clearCachedAdmin,
  peekCachedAdmin,
  requireAdminRoute,
  type AdminContext,
} from '~/lib/admin'
const route = useRoute()
const { session, permissions } = usePortalAuth()
const { roles, loaded: rolesLoaded, error: rolesError, retry: retryRoles } = useSessionRoles()
const client = usePortal()
const ctx = shallowRef<AdminContext>()
const error = ref<'unavailable' | 'denied'>()
const retry = ref(0)
defineSlots<{ default(props: { ctx: AdminContext }): unknown }>()

const slotKey = computed(
  () => `${ctx.value?.session.user.id ?? ''}:${ctx.value?.permissions.join(',') ?? ''}`,
)

const openAdminRoutes = new Set([
  '/admin',
  '/admin/directory',
  '/admin/platform',
  '/admin/operations',
  '/topics',
  '/workbench',
])

function onRetry() {
  if (rolesError.value) retryRoles()
  retry.value++
}

watch(
  [
    () => session.value?.user.id,
    () => permissions.value.join(','),
    () => route.path,
    rolesLoaded,
    rolesError,
    retry,
  ],
  async ([userId, , path, isRolesLoaded, currentRolesError], old, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = ctrl.signal
    const currentSession = session.value
    const sameUser = Boolean(userId && old && old[0] === userId && ctx.value?.session.user.id === userId)
    if (!sameUser) {
      ctx.value = undefined
    }
    error.value = undefined
    try {
      if (!client || !currentSession || !userId) {
        ctx.value = undefined
        throw new Error('denied')
      }
      if (currentRolesError) {
        clearCachedAdmin(userId)
        ctx.value = undefined
        error.value = currentRolesError
        return
      }
      const cached = peekCachedAdmin(userId, permissions.value)
      if (!isRolesLoaded && !cached) return
      const resolvedRoles = isRolesLoaded ? roles.value : cached!.roles
      const resolvedZone =
        ctx.value?.session.user.id === userId ? ctx.value.zone : (cached?.zone ?? 'Europe/Berlin')
      const candidate: AdminContext = {
        client,
        session: currentSession,
        permissions: permissions.value,
        roles: resolvedRoles,
        zone: resolvedZone,
        signal,
      }
      if (!openAdminRoutes.has(path)) {
        try {
          requireAdminRoute(candidate, path)
        } catch (cause) {
          ctx.value = undefined
          throw cause
        }
      }
      if (cached || sameUser) {
        ctx.value = candidate
      }
      const active = await activeAdmin(
        {
          client,
          session: currentSession,
          permissions: permissions.value,
          signal,
        },
        isRolesLoaded ? roles.value : cached?.roles,
      )
      if (signal.aborted) return
      if (!openAdminRoutes.has(path)) {
        requireAdminRoute(active, path)
      }
      ctx.value = active
    } catch (cause) {
      if (!signal.aborted) {
        if (userId) clearCachedAdmin(userId)
        ctx.value = undefined
        error.value = adminFailure(cause)
      }
    }
  },
  { immediate: true, flush: 'sync' },
)
</script>
<template>
  <AsyncState v-if="error" :state="error" @retry="onRetry" />
  <AsyncState v-else-if="!ctx" state="loading" variant="detail" />
  <div v-else :key="slotKey" class="contents"><slot :ctx="ctx" /></div>
</template>
