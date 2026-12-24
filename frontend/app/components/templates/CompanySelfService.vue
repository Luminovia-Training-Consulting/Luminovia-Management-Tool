<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const CompanyContracts = defineAsyncComponent(() => import('~/components/templates/CompanyContracts.vue'))
const CompanyDispatch = defineAsyncComponent(() => import('~/components/templates/CompanyDispatch.vue'))
const CompanyParticipants = defineAsyncComponent(
  () => import('~/components/templates/CompanyParticipants.vue'),
)
const CompanyRoster = defineAsyncComponent(() => import('~/components/templates/CompanyRoster.vue'))
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { membershipCompanies, type ContractCompany } from '~/lib/company-contracts'
import { companyFailure, type Company, type CompanyContext } from '~/lib/company-directory'
import { getNumberFormatter } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'

const route = useRoute()
const router = useRouter()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const { capabilities } = useInstallation()

const tabItems = [
  { value: 'roster', slot: 'roster', label: 'Dozenten & Sperren' },
  { value: 'dispatch', slot: 'dispatch', label: 'Klassen & Standardkontakt' },
  { value: 'participants', slot: 'participants', label: 'Teilnehmende' },
  { value: 'contracts', slot: 'contracts', label: 'Rahmenverträge' },
]
const validTabs = new Set<string>(tabItems.map((item) => item.value))
const defaultTab = 'roster'

function parseTabQuery(raw: unknown): string {
  const candidate = Array.isArray(raw) ? raw[0] : raw
  return typeof candidate === 'string' && validTabs.has(candidate) ? candidate : defaultTab
}

const companies = shallowRef<ContractCompany[]>([])
const selectedId = ref('')
const activeTab = ref(parseTabQuery(route.query.tab))
const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
const retry = ref(0)
const baseCtx = shallowRef<CompanyContext>()
const countFormatter = getNumberFormatter('de-DE', {})

watch(
  () => route.query.tab,
  (raw) => {
    const next = parseTabQuery(raw)
    if (activeTab.value !== next) activeTab.value = next
  },
)

watch(activeTab, (next) => {
  const normalized = validTabs.has(next) ? next : defaultTab
  const current = Array.isArray(route.query.tab) ? route.query.tab[0] : route.query.tab
  const target = normalized === defaultTab ? undefined : normalized
  if (current === target) return
  const query = { ...route.query }
  if (target === undefined) delete query.tab
  else query.tab = target
  void router.replace({ query })
})

watch(
  [() => session.value?.user.id, () => permissions.value.join(','), retry],
  async (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    companies.value = []
    selectedId.value = ''
    baseCtx.value = undefined
    state.value = 'loading'
    if (!client || !session.value) {
      state.value = 'denied'
      return
    }
    const ctx: CompanyContext = {
      client,
      session: session.value,
      permissions: permissions.value,
      signal: controller.signal,
    }
    try {
      const rows = await membershipCompanies(ctx)
      if (controller.signal.aborted) return
      const active = rows.filter((row) => !row.archived_at)
      if (!active.length) {
        state.value = 'denied'
        return
      }
      companies.value = active
      baseCtx.value = ctx
      selectedId.value = active[0]!.id
      state.value = 'ready'
    } catch (error) {
      if (!controller.signal.aborted) state.value = companyFailure(error)
    }
  },
  { immediate: true, flush: 'sync' },
)

const selectedRow = computed(() => companies.value.find((row) => row.id === selectedId.value))
const selectedCompany = computed<Company | undefined>(() => {
  const row = selectedRow.value
  if (!row) return undefined
  return {
    id: row.id,
    name: row.name,
    country: null,
    city: null,
    industry: null,
    time_zone: null,
    tags: [],
    archived_at: row.archived_at ?? null,
  }
})
const selfCtx = computed<CompanyContext | undefined>(() => {
  if (!baseCtx.value || !selectedRow.value) return undefined
  return { ...baseCtx.value, companySelfService: true }
})
const lmsActive = computed(() => capabilities.value?.lms)
const companyItems = computed(() => companies.value.map((row) => ({ label: row.name, value: row.id })))
function onCompanyChange(value: unknown) {
  if (typeof value === 'string') selectedId.value = value
}
</script>

<template>
  <AsyncState v-if="state !== 'ready'" :state="state" @retry="retry++" />
  <section v-else-if="selectedCompany && selfCtx" class="mx-auto grid max-w-6xl min-w-0 gap-5">
    <div v-if="companies.length > 1" class="max-w-sm">
      <label class="grid gap-1 text-sm font-medium">
        Unternehmen auswählen
        <USelect
          :model-value="selectedId"
          :items="companyItems"
          aria-label="Unternehmen auswählen"
          @update:model-value="onCompanyChange"
        />
      </label>
    </div>

    <PageHeader
      :title="selectedCompany.name"
      eyebrow="Unternehmen"
      accent="mint"
      description="Lehrkräfte, Zugriffssperren, Klassen, Standardkontakte und Teilnehmende verwalten."
      :level="2"
    >
      <template #actions>
        <UButton
          to="/courses/exchange"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-file-json"
          class="rounded-full"
        >
          Kursimport &amp; Export
        </UButton>
        <UButton
          to="/courses"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-book-open"
          class="rounded-full"
        >
          Kurse
        </UButton>
        <UButton
          to="/learning"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-graduation-cap"
          class="rounded-full"
        >
          Meine Kurse
        </UButton>
        <UButton
          to="/profile/contracts"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-file-signature"
          class="rounded-full"
        >
          Verträge
        </UButton>
        <UButton
          to="/client/finance"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-wallet"
          class="rounded-full"
        >
          Finanzen
        </UButton>
        <UButton
          to="/client/finance/analytics"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-bar-chart-3"
          class="rounded-full"
        >
          Auswertungen
        </UButton>
      </template>
    </PageHeader>

    <dl class="grid grid-cols-1 gap-3 sm:grid-cols-3" aria-label="Unternehmensstatus">
      <UCard
        :class="portalCardClass({ accent: 'mint', surface: 'tinted' })"
        :ui="{ body: 'flex items-center justify-between gap-3 p-4' }"
      >
        <div class="min-w-0 space-y-0.5">
          <dt class="text-xs font-medium text-muted-foreground">Aktive Unternehmen</dt>
          <dd class="font-display text-xl font-semibold tabular-nums">
            {{ countFormatter.format(companies.length) }}
          </dd>
        </div>
        <UIcon name="i-lucide-building-2" class="size-5 shrink-0 text-tone" aria-hidden="true" />
      </UCard>
      <UCard
        :class="portalCardClass({ accent: 'blue', surface: 'tinted' })"
        :ui="{ body: 'flex items-center justify-between gap-3 p-4' }"
      >
        <div class="min-w-0 space-y-0.5">
          <dt class="text-xs font-medium text-muted-foreground">Self-Service-Bereiche</dt>
          <dd class="font-display text-xl font-semibold tabular-nums">
            {{ countFormatter.format(tabItems.length) }}
          </dd>
        </div>
        <UIcon name="i-lucide-layers" class="size-5 shrink-0 text-tone" aria-hidden="true" />
      </UCard>
      <UCard
        :class="portalCardClass({ accent: 'lilac', surface: 'tinted' })"
        :ui="{ body: 'flex items-center justify-between gap-3 p-4' }"
      >
        <div class="min-w-0 space-y-1">
          <dt class="text-xs font-medium text-muted-foreground">Status</dt>
          <dd class="flex flex-wrap items-center gap-1.5">
            <UBadge color="success" variant="subtle">Aktiv</UBadge>
            <UBadge v-if="lmsActive === true" color="info" variant="subtle">LMS aktiv</UBadge>
            <UBadge v-else-if="lmsActive === false" color="neutral" variant="outline">Kein LMS</UBadge>
          </dd>
        </div>
        <UIcon name="i-lucide-graduation-cap" class="size-5 shrink-0 text-tone" aria-hidden="true" />
      </UCard>
    </dl>

    <UTabs
      :model-value="activeTab"
      :items="tabItems"
      aria-label="Unternehmensbereiche"
      class="w-full min-w-0"
      :ui="{ content: 'min-w-0 pt-2' }"
      @update:model-value="activeTab = String($event)"
    >
      <template #roster>
        <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'p-5' }">
          <CompanyRoster
            :key="'roster-' + selectedCompany.id"
            :ctx="selfCtx"
            :company="selectedCompany"
            auto-load-blocks
            auto-load-roster
            embedded
          />
        </UCard>
      </template>
      <template #dispatch>
        <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'p-5' }">
          <CompanyDispatch
            :key="'dispatch-' + selectedCompany.id"
            :ctx="selfCtx"
            :company="selectedCompany"
            auto-load
            embedded
          />
        </UCard>
      </template>
      <template #participants>
        <UCard :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'p-5' }">
          <CompanyParticipants
            :key="'participants-' + selectedCompany.id"
            :ctx="selfCtx"
            :company="selectedCompany"
            auto-load
            embedded
          />
        </UCard>
      </template>
      <template #contracts>
        <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'p-5' }">
          <CompanyContracts
            :key="'contracts-' + selectedCompany.id"
            :ctx="selfCtx"
            :company="selectedCompany"
            auto-open
          />
        </UCard>
      </template>
    </UTabs>
  </section>
</template>
