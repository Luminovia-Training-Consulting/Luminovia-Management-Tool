<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { useRuntimeConfig, useRoute } from '#app'
import { ArrowLeft } from 'lucide-vue-next'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseExchangeImport from '~/components/templates/CourseExchangeImport.vue'
const ExchangeExport = defineAsyncComponent(() => import('~/components/templates/ExchangeExport.vue'))
const CourseCatalogueExportDialog = defineAsyncComponent(
  () => import('~/components/templates/CourseCatalogueExportDialog.vue'),
)
import { exchangeAccess, type ExchangeContext } from '~/lib/course-exchange'
import { exchangeError } from '~/lib/exchange-errors'
import type { Access } from '~/lib/exchange-review'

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

function context(signal?: AbortSignal): ExchangeContext {
  if (!portal || !session.value) throw new Error('session_changed')
  return {
    client: portal,
    session: session.value,
    permissions: permissions.value,
    signal: signal ? AbortSignal.any([scope.signal, signal]) : scope.signal,
    config,
  }
}

const exportContext = computed(() => (access.value && showExport.value ? context() : undefined))

async function initialize() {
  scope.abort()
  scope = new AbortController()
  access.value = undefined
  initialCompany.value = ''
  denied.value = false
  opening.value = true
  const signal = scope.signal
  try {
    const result = await exchangeAccess(context())
    if (signal.aborted) return
    const preferred = result.companies.find((c) => c.id === route.query.company)
    initialCompany.value = preferred?.id ?? (result.companies.length === 1 ? result.companies[0]!.id : '')
    access.value = result
  } catch (error) {
    if (signal.aborted) return
    denied.value = exchangeError(error, 'check').code === '42501'
  } finally {
    if (!signal.aborted) opening.value = false
  }
}

watch(
  () => [session.value?.user.id ?? '', ...permissions.value].sort().join(','),
  () => void initialize(),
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
        <Button variant="outline" shape="pill" as-child
          ><NuxtLink to="/courses"><ArrowLeft aria-hidden="true" />Kurse</NuxtLink></Button
        >
      </template>
    </PageHeader>
    <AsyncState v-if="opening" state="loading" />
    <AsyncState v-else-if="!access" :state="denied ? 'denied' : 'unavailable'" @retry="initialize" />
    <div v-else class="grid min-w-0 items-start gap-6 lg:grid-cols-[minmax(0,1fr)_20rem]">
      <CourseExchangeImport :access="access" :initial-company="initialCompany" :make-context="context" />
      <aside class="grid min-w-0 gap-4">
        <template v-if="access.scope === 'staff'">
          <ExchangeExport v-if="exportContext" :context="exportContext" :offers="access.offers" />
          <Card v-else accent="blue" class="grid gap-3 rounded-2xl"
            ><h3 class="font-display text-base font-semibold tracking-tight">JSON exportieren</h3>
            <p class="text-sm text-muted-foreground">
              Vorlagen, Durchführungen und Aufträge mit ausgewählten Anhängen herunterladen.
            </p>
            <Button variant="accent" shape="pill" @click="showExport = true">Export öffnen</Button></Card
          >
        </template>
        <Card accent="mint" class="grid gap-3 rounded-2xl">
          <h3 class="font-display text-base font-semibold tracking-tight">Katalogexport (JSON)</h3>
          <p class="text-sm text-muted-foreground">
            {{
              access.scope === 'staff'
                ? 'Mehrere Kurse, Entwürfe oder Vorlagen gefiltert oder einzeln als JSON-Datei exportieren.'
                : 'Kurse und Vorlagen deines Unternehmens ohne interne Preisdaten als JSON herunterladen.'
            }}
          </p>
          <CourseCatalogueExportDialog :actor="session?.user.id" variant="tinted" />
        </Card>
      </aside>
    </div>
  </div>
</template>
