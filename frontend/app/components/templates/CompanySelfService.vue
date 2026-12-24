<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  BarChart3,
  BookOpen,
  Building2,
  FileJson,
  FileSignature,
  GraduationCap,
  Layers,
  Wallet,
} from 'lucide-vue-next'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const CompanyContracts = defineAsyncComponent(() => import('~/components/templates/CompanyContracts.vue'))
const CompanyDispatch = defineAsyncComponent(() => import('~/components/templates/CompanyDispatch.vue'))
const CompanyParticipants = defineAsyncComponent(
  () => import('~/components/templates/CompanyParticipants.vue'),
)
const CompanyRoster = defineAsyncComponent(() => import('~/components/templates/CompanyRoster.vue'))
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Tabs from '~/components/ui/Tabs.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { membershipCompanies, type ContractCompany } from '~/lib/company-contracts'
import { companyFailure, type Company, type CompanyContext } from '~/lib/company-directory'
import { getNumberFormatter } from '~/lib/format-cache'

const route = useRoute()
const router = useRouter()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const { capabilities } = useInstallation()

const tabItems = [
  { value: 'roster', label: 'Dozenten & Sperren' },
  { value: 'dispatch', label: 'Klassen & Standardkontakt' },
  { value: 'participants', label: 'Teilnehmende' },
  { value: 'contracts', label: 'Rahmenverträge' },
] as const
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
</script>

<template>
  <AsyncState v-if="state !== 'ready'" :state="state" @retry="retry++" />
  <section v-else-if="selectedCompany && selfCtx" class="mx-auto grid min-w-0 max-w-6xl gap-5">
    <div v-if="companies.length > 1" class="max-w-sm">
      <label class="grid gap-1 text-sm font-medium">
        Unternehmen auswählen
        <Select v-model="selectedId" aria-label="Unternehmen auswählen">
          <option v-for="row in companies" :key="row.id" :value="row.id">{{ row.name }}</option>
        </Select>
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
        <Button as-child variant="outline" size="sm" shape="pill">
          <NuxtLink to="/courses/exchange">
            <FileJson class="size-4" aria-hidden="true" />
            Kursimport &amp; Export
          </NuxtLink>
        </Button>
        <Button as-child variant="outline" size="sm" shape="pill">
          <NuxtLink to="/courses">
            <BookOpen class="size-4" aria-hidden="true" />
            Kurse
          </NuxtLink>
        </Button>
        <Button as-child variant="outline" size="sm" shape="pill">
          <NuxtLink to="/learning">
            <GraduationCap class="size-4" aria-hidden="true" />
            Meine Kurse
          </NuxtLink>
        </Button>
        <Button as-child variant="outline" size="sm" shape="pill">
          <NuxtLink to="/profile/contracts">
            <FileSignature class="size-4" aria-hidden="true" />
            Verträge
          </NuxtLink>
        </Button>
        <Button as-child variant="outline" size="sm" shape="pill">
          <NuxtLink to="/client/finance">
            <Wallet class="size-4" aria-hidden="true" />
            Finanzen
          </NuxtLink>
        </Button>
        <Button as-child variant="outline" size="sm" shape="pill">
          <NuxtLink to="/client/finance/analytics">
            <BarChart3 class="size-4" aria-hidden="true" />
            Auswertungen
          </NuxtLink>
        </Button>
      </template>
    </PageHeader>

    <dl class="grid grid-cols-1 gap-3 sm:grid-cols-3" aria-label="Unternehmensstatus">
      <Card accent="mint" surface="tinted" class="flex items-center justify-between gap-3 rounded-2xl p-4">
        <div class="min-w-0 space-y-0.5">
          <dt class="text-xs font-medium text-muted-foreground">Aktive Unternehmen</dt>
          <dd class="font-display text-xl font-semibold tabular-nums">
            {{ countFormatter.format(companies.length) }}
          </dd>
        </div>
        <Building2 class="size-5 shrink-0 text-tone" aria-hidden="true" />
      </Card>
      <Card accent="blue" surface="tinted" class="flex items-center justify-between gap-3 rounded-2xl p-4">
        <div class="min-w-0 space-y-0.5">
          <dt class="text-xs font-medium text-muted-foreground">Self-Service-Bereiche</dt>
          <dd class="font-display text-xl font-semibold tabular-nums">
            {{ countFormatter.format(tabItems.length) }}
          </dd>
        </div>
        <Layers class="size-5 shrink-0 text-tone" aria-hidden="true" />
      </Card>
      <Card accent="lilac" surface="tinted" class="flex items-center justify-between gap-3 rounded-2xl p-4">
        <div class="min-w-0 space-y-1">
          <dt class="text-xs font-medium text-muted-foreground">Status</dt>
          <dd class="flex flex-wrap items-center gap-1.5">
            <Badge variant="success">Aktiv</Badge>
            <Badge v-if="lmsActive === true" variant="info">LMS aktiv</Badge>
            <Badge v-else-if="lmsActive === false" variant="neutral">Kein LMS</Badge>
          </dd>
        </div>
        <GraduationCap class="size-5 shrink-0 text-tone" aria-hidden="true" />
      </Card>
    </dl>

    <Tabs v-model="activeTab" :items="tabItems" label="Unternehmensbereiche">
      <template #roster>
        <Card accent="mint" class="rounded-2xl p-5">
          <CompanyRoster
            :key="'roster-' + selectedCompany.id"
            :ctx="selfCtx"
            :company="selectedCompany"
            auto-load-blocks
            auto-load-roster
            embedded
          />
        </Card>
      </template>
      <template #dispatch>
        <Card accent="blue" class="rounded-2xl p-5">
          <CompanyDispatch
            :key="'dispatch-' + selectedCompany.id"
            :ctx="selfCtx"
            :company="selectedCompany"
            auto-load
            embedded
          />
        </Card>
      </template>
      <template #participants>
        <Card accent="peach" class="rounded-2xl p-5">
          <CompanyParticipants
            :key="'participants-' + selectedCompany.id"
            :ctx="selfCtx"
            :company="selectedCompany"
            auto-load
            embedded
          />
        </Card>
      </template>
      <template #contracts>
        <Card accent="lilac" class="rounded-2xl p-5">
          <CompanyContracts
            :key="'contracts-' + selectedCompany.id"
            :ctx="selfCtx"
            :company="selectedCompany"
            auto-open
          />
        </Card>
      </template>
    </Tabs>
  </section>
</template>
