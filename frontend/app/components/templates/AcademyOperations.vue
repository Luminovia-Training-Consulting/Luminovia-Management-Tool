<script setup lang="ts">
import { shallowRef, watch, ref } from 'vue'
import { useRuntimeConfig, useHead } from '#imports'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { usePortal } from '~/composables/usePortal'
import type { AdminContext } from '~/lib/admin'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Alert from '~/components/ui/Alert.vue'
const { title } = defineProps<{ title: string }>()
useHead({ title })
const client = usePortal()
const { ready: authReady, session, permissions } = usePortalAuth()
const { capabilities, state: installState, refresh: refreshInstall } = useInstallation()
const installationId = useRuntimeConfig().public.installationId
const ctx = shallowRef<AdminContext>()
const revision = ref(0)
watch(
  [
    () => session.value?.user.id ?? '',
    permissions,
    () => capabilities.value?.academy,
    () => capabilities.value?.writable,
  ],
  ([userId, rights, academy, writable], _, cleanup) => {
    const actor = session.value
    ctx.value = undefined
    if (!userId || !actor || !client || !installationId || !academy || writable === undefined) return
    const controller = new AbortController()
    cleanup(() => controller.abort())
    revision.value++
    ctx.value = {
      client,
      session: actor,
      signal: controller.signal,
      permissions: rights,
      roles: [],
      zone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
      academy: { installationId, writable },
    }
  },
  { immediate: true, flush: 'sync' },
)
</script>
<template>
  <section v-if="ctx" :key="revision" class="grid min-w-0 gap-4">
    <PageHeader :level="2" accent="mint" :title="title" />
    <Alert v-if="!ctx.academy?.writable" tone="info">
      Die Lizenz befindet sich in der Kulanzphase. Änderungen sind eingeschränkt.
    </Alert>
    <slot :ctx="ctx" />
  </section>
  <AsyncState v-else-if="!authReady || installState === 'loading' || !capabilities" state="loading" />
  <AsyncState v-else-if="installState === 'unavailable'" state="unavailable" @retry="refreshInstall" />
  <AsyncState v-else state="denied" />
</template>
