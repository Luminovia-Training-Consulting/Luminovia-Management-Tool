<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { useRuntimeConfig, useRoute } from '#app'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseExchangeImport from '~/components/templates/CourseExchangeImport.vue'
import { portalCardClass } from '~/lib/tones'
import { abortSignalAny } from '~/lib/abort-signal'
const ExchangeExport = defineAsyncComponent(() => import('~/components/templates/ExchangeExport.vue'))
const CourseCatalogueExportDialog = defineAsyncComponent(
  () => import('~/components/templates/CourseCatalogueExportDialog.vue'),
)
import { exchangeAccess, type ExchangeContext } from '~/lib/course-exchange'
import { exchangeError } from '~/lib/exchange-errors'
import type { Access } from '~/lib/exchange-review'
import { fetchPortalQuery } from '~/lib/query-client'

const portal = usePortal()
const { session, permissions } = usePortalAuth()
const route = useRoute()
const config = useRuntimeConfig().public
const access = shallowRef<Access>()
const initialCompany = ref('')
const denied = ref(false)
const opening = ref(false)
const showExport = ref(!!(route.query.job || route.query.template || route.query.run))
let scope = new AbortController()
let activeUserKey = ''

function context(signal?: AbortSignal): ExchangeContext {
  if (!portal || !session.value) throw new Error('session_changed')
  return {
    client: portal,
    session: session.value,
    permissions: permissions.value,
    signal: signal ? abortSignalAny([scope.signal, signal]) : scope.signal,
    config,
  }
}

const exportContext = computed(() => (access.value && showExport.value ? context() : undefined))

async function initialize(force = false) {
  const userId = session.value?.user.id ?? ''
  const userKey = [userId, ...permissions.value].sort().join(',')
  const sameScope = activeUserKey === userKey && access.value !== undefined
  activeUserKey = userKey
  scope.abort()
  scope = new AbortController()
  denied.value = false
  if (!sameScope) {
    access.value = undefined
    initialCompany.value = ''
    opening.value = true
  }
  const signal = scope.signal
  if (!portal || !session.value) {
    opening.value = false
    denied.value = true
    return
  }
  try {
    const result = await fetchPortalQuery(
      {
        userId,
        key: `exchange:access:${userKey}`,
        ttlMs: 30_000,
        force,
        signal,
      },
      (sharedSignal) => exchangeAccess(context(sharedSignal)),
    )
    if (signal.aborted) return
    const preferred = result.companies.find((c) => c.id === route.query.company)
    initialCompany.value = preferred?.id ?? (result.companies.length === 1 ? result.companies[0]!.id : '')
    access.value = result
  } catch (error) {
    if (signal.aborted) return
    if (!sameScope) {
      denied.value = exchangeError(error, 'check').code === '42501'
    }
  } finally {
    if (!signal.aborted) opening.value = false
  }
}

watch(
  () => [session.value?.user.id ?? '', ...permissions.value].sort().join(','),
  () => void initialize(false),
  { immediate: true },
)
onScopeDispose(() => {
  scope.abort()
})
</script>
<template>
  <div class="mx-auto min-w-0 max-w-6xl space-y-6">
    <PageHeader
      :level="2"
      accent="lilac"
      title="Kursdaten übertragen"
      description="Kursdateien, Vorlagen und Aufträge als JSON importieren oder gebündelt exportieren."
    >
      <template #actions>
        <UButton
          to="/courses"
          color="neutral"
          variant="outline"
          icon="i-lucide-arrow-left"
          class="rounded-full"
          >Kurse</UButton
        >
      </template>
    </PageHeader>
    <AsyncState v-if="opening" state="loading" variant="detail" />
    <AsyncState v-else-if="!access" :state="denied ? 'denied' : 'unavailable'" @retry="initialize(true)" />
    <div v-else class="grid min-w-0 items-start gap-6 lg:grid-cols-[minmax(0,1fr)_20rem]">
      <CourseExchangeImport :access="access" :initial-company="initialCompany" :make-context="context" />
      <aside aria-label="Exportaktionen" class="grid min-w-0 gap-4">
        <template v-if="access.scope === 'staff'">
          <ExchangeExport v-if="exportContext" :context="exportContext" :offers="access.offers" />
          <UCard v-else :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid gap-3' }"
            ><h3 class="font-display text-base font-semibold tracking-tight">JSON exportieren</h3>
            <p class="text-sm text-muted">
              Vorlagen, Durchführungen und Aufträge mit ausgewählten Anhängen herunterladen.
            </p>
            <UButton
              color="warning"
              variant="soft"
              class="rounded-full border border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
              @click="showExport = true"
              >Export öffnen</UButton
            ></UCard
          >
        </template>
        <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid gap-3' }">
          <h3 class="font-display text-base font-semibold tracking-tight">Katalogexport (JSON)</h3>
          <p class="text-sm text-muted">
            {{
              access.scope === 'staff'
                ? 'Mehrere Kurse, Entwürfe oder Vorlagen gefiltert oder einzeln als JSON-Datei exportieren.'
                : 'Kurse und Vorlagen deines Unternehmens ohne interne Preisdaten als JSON herunterladen.'
            }}
          </p>
          <CourseCatalogueExportDialog :actor="session?.user.id" variant="tinted" />
        </UCard>
      </aside>
    </div>
  </div>
</template>
