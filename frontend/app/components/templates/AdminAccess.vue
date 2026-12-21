<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue'
import { useRoute } from '#app'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { activeAdmin, adminFailure, requireAdminRoute, type AdminContext } from '~/lib/admin'
const route = useRoute()
const { session, permissions } = usePortalAuth()
const client = usePortal()
const ctx = shallowRef<AdminContext>()
const error = ref<'unavailable' | 'denied'>()
const retry = ref(0)
defineSlots<{ default(props: { ctx: AdminContext }): unknown }>()
watch(
  [session, permissions, () => route.path, retry],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = ctrl.signal
    ctx.value = undefined
    error.value = undefined
    try {
      if (!client || !session.value) throw new Error('denied')
      const active = await activeAdmin({
        client,
        session: session.value,
        permissions: permissions.value,
        signal,
      })
      if (signal.aborted) return
      // The public catalogue and assigned task reads are scoped by Rust.
      // Archived taxonomy entries and mutations have separate checks.
      if (
        ![
          '/admin',
          '/admin/directory',
          '/admin/platform',
          '/admin/operations',
          '/topics',
          '/workbench',
        ].includes(route.path)
      )
        requireAdminRoute(active, route.path)
      ctx.value = active
    } catch (cause) {
      if (!signal.aborted) error.value = adminFailure(cause)
    }
  },
  { immediate: true },
)
</script>
<template>
  <AsyncState v-if="error" :state="error" @retry="retry++" />
  <AsyncState v-else-if="!ctx" state="loading" />
  <slot v-else :ctx="ctx" />
</template>
