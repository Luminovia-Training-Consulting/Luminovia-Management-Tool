<script setup lang="ts">
import { ArrowLeft, Plus, Inbox, LifeBuoy } from 'lucide-vue-next'
import { useRoute, useRouter } from '#app'
import { useHead } from '#imports'
import { ref, computed, defineAsyncComponent, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { desk, type Desk } from '~/lib/support'
import { adminFailure } from '~/lib/admin'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import SupportInbox from '~/components/templates/SupportInbox.vue'
const SupportTicket = defineAsyncComponent(() => import('~/components/templates/SupportTicket.vue'))
const SupportCreate = defineAsyncComponent(() => import('~/components/templates/SupportCreate.vue'))
const props = defineProps<{ staff: boolean }>()
const route = useRoute()
const router = useRouter()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const canManage = computed(() => permissions.value.includes('support.manage'))
const base = computed(() => (props.staff ? '/admin/platform/support' : '/support'))
const title = computed(() => (props.staff ? 'Support-Posteingang' : 'Meine Supporttickets'))
useHead(() => ({ title: title.value }))
const id = computed(() => (typeof route.params.id === 'string' ? route.params.id.toLowerCase() : ''))
const creating = computed(() => !id.value && !props.staff && route.query.new === '1')
const ctx = shallowRef<Desk>()
const failed = ref<'unavailable' | 'denied'>()
const retry = ref(0)
const back = computed(() => ({ path: base.value, query: { q: route.query.q, status: route.query.status } }))
watch(
  [() => session.value?.user.id, () => permissions.value.join(','), () => props.staff, retry],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = ctrl.signal
    ctx.value = undefined
    failed.value = undefined
    try {
      if (!client || !session.value) throw new Error('denied')
      const result = await desk(
        { client, session: session.value, permissions: permissions.value, signal },
        props.staff,
      )
      if (!signal.aborted) ctx.value = result
    } catch (cause) {
      if (!signal.aborted) failed.value = adminFailure(cause)
    }
  },
  { immediate: true },
)
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader :level="2" accent="pink" :title="title">
      <template #actions>
        <Button v-if="!id && !creating && canManage && !staff" variant="outline" shape="pill" as-child
          ><NuxtLink to="/admin/platform/support"
            ><Inbox aria-hidden="true" />Support-Posteingang</NuxtLink
          ></Button
        >
        <Button v-else-if="!id && !creating && staff" variant="outline" shape="pill" as-child
          ><NuxtLink to="/support"><LifeBuoy aria-hidden="true" />Meine Tickets</NuxtLink></Button
        >
        <Button v-if="id || creating" variant="outline" shape="pill" as-child
          ><NuxtLink :to="back"><ArrowLeft aria-hidden="true" />Zur Übersicht</NuxtLink></Button
        >
        <Button v-else-if="ctx && !staff" variant="brand" shape="pill" as-child
          ><NuxtLink :to="{ path: base, query: { ...back.query, new: '1' } }"
            ><Plus aria-hidden="true" />Neues Ticket</NuxtLink
          ></Button
        >
      </template>
    </PageHeader>
    <AsyncState v-if="failed" :state="failed" @retry="retry++" />
    <AsyncState v-else-if="!ctx" state="loading" />
    <SupportTicket v-else-if="id" :key="id" :ctx="ctx" :id="id" />
    <SupportCreate v-else-if="creating" :ctx="ctx" @created="router.replace('/support/' + $event)" />
    <SupportInbox v-else :key="base" :ctx="ctx" :base="base" />
  </section>
</template>
