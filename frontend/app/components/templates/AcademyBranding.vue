<script setup lang="ts">
import { shallowRef, defineAsyncComponent, watch } from 'vue'
import { useRuntimeConfig } from '#imports'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import type { AdminContext } from '~/lib/admin'
import Button from '~/components/ui/Button.vue'
const AdminBranding = defineAsyncComponent(() => import('./AdminBranding.vue'))
const props = defineProps<{ client: SupabaseClient; session: Session }>()
const config = useRuntimeConfig().public
const ctx = shallowRef<AdminContext>()
let controller: AbortController | undefined
watch(
  () => props.session,
  (_, __, cleanup) => {
    ctx.value = undefined
    cleanup(() => controller?.abort())
  },
  { immediate: true, flush: 'sync' },
)
function toggle() {
  controller?.abort()
  if (ctx.value) {
    ctx.value = undefined
    return
  }
  if (!config.installationId || config.installationEdition === 'internal') return
  controller = new AbortController()
  ctx.value = {
    client: props.client,
    session: props.session,
    signal: controller.signal,
    permissions: [],
    roles: [],
    zone: 'UTC',
    academy: { branding: true, writable: true, installationId: config.installationId },
  }
}
</script>
<template>
  <Button variant="tinted" shape="pill" class="justify-self-start" :aria-expanded="!!ctx" @click="toggle">{{
    ctx ? 'Erscheinungsbild schließen' : 'Erscheinungsbild bearbeiten'
  }}</Button>
  <AdminBranding v-if="ctx" :ctx="ctx" embedded />
</template>
