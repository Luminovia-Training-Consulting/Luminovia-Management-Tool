<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { ref, computed, defineAsyncComponent, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { peekPortalQuery, portalDomainKey, SWR_STALE_WINDOW_MS, swrPortalQuery } from '~/lib/query-client'
import {
  desk,
  inboxRaw,
  states,
  type Desk,
  type Inbox as SupportInboxPage,
  type SupportContext,
} from '~/lib/support'
import { adminFailure } from '~/lib/admin'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SupportInbox from '~/components/templates/SupportInbox.vue'
const SupportTicket = defineAsyncComponent(() => import('~/components/templates/SupportTicket.vue'))
const SupportCreate = defineAsyncComponent(() => import('~/components/templates/SupportCreate.vue'))
const props = defineProps<{ staff: boolean }>()
const route = useRoute()
const router = useRouter()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const { roles } = useSessionRoles(() => props.staff)
const isAdmin = computed(() => roles.value.includes('admin') || roles.value.includes('owner'))
const canManage = computed(() => permissions.value.includes('support.manage'))
const base = computed(() => (props.staff ? '/admin/platform/support' : '/support'))
const title = computed(() => (props.staff ? 'Support-Posteingang' : 'Meine Supporttickets'))
const id = computed(() => {
  const raw = 'id' in route.params ? route.params.id : undefined
  return typeof raw === 'string' ? raw.toLowerCase() : ''
})
const creating = computed(() => !id.value && !props.staff && route.query.new === '1')
const isInboxView = computed(() => !id.value && !creating.value)
const rawDesk = shallowRef<Desk>()
const ctx = computed<Desk | undefined>(() =>
  rawDesk.value ? { ...rawDesk.value, isAdmin: isAdmin.value } : undefined,
)
const prefetchedInbox = shallowRef<SupportInboxPage>()
const prefetchedKey = ref('')
const failed = ref<'unavailable' | 'denied'>()
const retry = ref(0)
const back = computed(() => ({ path: base.value, query: { q: route.query.q, status: route.query.status } }))

const initialChoices: Record<string, string> = props.staff
  ? { active: 'Aktiv', finished: 'Abgeschlossen', ...states }
  : states
function initialFilters() {
  const search = typeof route.query.q === 'string' ? route.query.q.slice(0, 200).trim() : ''
  const rawStatus = route.query.status
  const status =
    typeof rawStatus === 'string' && (rawStatus === '' || Object.hasOwn(initialChoices, rawStatus))
      ? rawStatus
      : props.staff
        ? 'active'
        : ''
  return { search, status }
}

const DESK_TTL_MS = 30_000
const INBOX_TTL_MS = 15_000

watch(
  [() => session.value?.user.id, () => permissions.value.join(','), () => props.staff, retry],
  async ([userId, permsKey, staff], _, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = ctrl.signal
    rawDesk.value = undefined
    prefetchedInbox.value = undefined
    prefetchedKey.value = ''
    failed.value = undefined
    try {
      const currentSession = session.value
      if (!client || !currentSession || !userId) throw new Error('denied')
      if (staff && !permissions.value.includes('support.manage')) throw new Error('denied')
      const scope = staff ? 'staff' : 'own'
      const reqCtx = { client, session: currentSession, permissions: permissions.value, signal }
      const deskLogicalKey = `support:desk:${scope}:${permsKey}`
      const deskCacheKey = portalDomainKey(userId, deskLogicalKey)
      const cachedContext = peekPortalQuery<SupportContext>(deskCacheKey)
      if (cachedContext && (!staff || cachedContext.can_manage)) {
        rawDesk.value = { ...reqCtx, staff, context: cachedContext }
      }
      const filters = initialFilters()
      const inboxKey = `support:inbox:${scope}:${filters.search}:${filters.status}:`
      const inboxCacheKey = portalDomainKey(userId, inboxKey)
      const shouldPrefetchInbox = isInboxView.value
      if (shouldPrefetchInbox) {
        const cachedPage = peekPortalQuery<SupportInboxPage>(
          inboxCacheKey,
          INBOX_TTL_MS + SWR_STALE_WINDOW_MS,
        )
        if (cachedPage) {
          prefetchedInbox.value = cachedPage
          prefetchedKey.value = inboxKey
        }
      }
      const deskPromise = swrPortalQuery(
        deskCacheKey,
        DESK_TTL_MS,
        async (sharedSignal) => {
          const loaded = await desk({ ...reqCtx, signal: sharedSignal }, staff)
          return loaded.context
        },
        (freshContext) => {
          if (signal.aborted) return
          if (staff && !freshContext.can_manage) {
            rawDesk.value = undefined
            prefetchedInbox.value = undefined
            failed.value = 'denied'
            return
          }
          rawDesk.value = { ...reqCtx, staff, context: freshContext }
        },
        signal,
      )
      const inboxPromise = shouldPrefetchInbox
        ? swrPortalQuery(
            inboxCacheKey,
            INBOX_TTL_MS,
            (sharedSignal) =>
              inboxRaw({ ...reqCtx, signal: sharedSignal }, staff, filters.search, filters.status, null),
            (freshPage) => {
              if (!signal.aborted && prefetchedKey.value === inboxKey) {
                prefetchedInbox.value = freshPage
              }
            },
            signal,
          )
        : undefined
      const [contextResult, inboxResult] = await Promise.allSettled([
        deskPromise,
        inboxPromise ?? Promise.resolve(undefined),
      ])
      if (signal.aborted) return
      if (contextResult.status === 'rejected') {
        throw contextResult.reason
      }
      const context = contextResult.value
      if (staff && !context.can_manage) {
        throw new Error('denied')
      }
      rawDesk.value = { ...reqCtx, staff, context }
      if (shouldPrefetchInbox && inboxResult.status === 'fulfilled' && inboxResult.value) {
        prefetchedInbox.value = inboxResult.value
        prefetchedKey.value = inboxKey
      }
    } catch (cause) {
      if (!signal.aborted) {
        rawDesk.value = undefined
        prefetchedInbox.value = undefined
        failed.value = adminFailure(cause)
      }
    }
  },
  { immediate: true },
)
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader :level="2" accent="pink" compact :title="title">
      <template #actions>
        <UButton
          v-if="!id && !creating && canManage && !staff"
          to="/admin/platform/support"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-inbox"
          class="rounded-full"
        >
          Support-Posteingang
        </UButton>
        <UButton
          v-else-if="!id && !creating && staff"
          to="/support"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-life-buoy"
          class="rounded-full"
        >
          Meine Tickets
        </UButton>
        <UButton
          v-if="id || creating"
          :to="back"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-arrow-left"
          class="rounded-full"
        >
          Zur Übersicht
        </UButton>
        <UButton
          v-else-if="ctx && !staff"
          :to="{ path: base, query: { ...back.query, new: '1' } }"
          color="primary"
          variant="solid"
          size="sm"
          icon="i-lucide-plus"
          class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
        >
          Neues Ticket
        </UButton>
      </template>
    </PageHeader>
    <AsyncState v-if="failed" :state="failed" @retry="retry++" />
    <AsyncState v-else-if="!ctx" state="loading" :variant="id || creating ? 'detail' : 'rows'" />
    <SupportTicket v-else-if="id" :key="id" :ctx="ctx" :id="id" />
    <SupportCreate v-else-if="creating" :ctx="ctx" @created="router.replace('/support/' + $event)" />
    <SupportInbox
      v-else
      :key="base"
      :ctx="ctx"
      :base="base"
      :initial-inbox="prefetchedInbox"
      :initial-query-key="prefetchedKey"
    />
  </section>
</template>
