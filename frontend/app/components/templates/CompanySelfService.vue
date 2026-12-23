<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { BookOpen, FileJson, FileSignature, Wallet } from 'lucide-vue-next'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const CompanyContracts = defineAsyncComponent(() => import('~/components/templates/CompanyContracts.vue'))
const CompanyDispatch = defineAsyncComponent(() => import('~/components/templates/CompanyDispatch.vue'))
const CompanyParticipants = defineAsyncComponent(
  () => import('~/components/templates/CompanyParticipants.vue'),
)
const CompanyRoster = defineAsyncComponent(() => import('~/components/templates/CompanyRoster.vue'))
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Tabs from '~/components/ui/Tabs.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { membershipCompanies, type ContractCompany } from '~/lib/company-contracts'
import { companyFailure, type Company, type CompanyContext } from '~/lib/company-directory'

const client = usePortal()
const { session, permissions } = usePortalAuth()

const companies = shallowRef<ContractCompany[]>([])
const selectedId = ref('')
const activeTab = ref('roster')
const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
const retry = ref(0)
const baseCtx = shallowRef<CompanyContext>()

const tabItems = [
  { value: 'roster', label: 'Dozenten & Sperren' },
  { value: 'dispatch', label: 'Klassen & Standardkontakt' },
  { value: 'participants', label: 'Teilnehmende' },
  { value: 'contracts', label: 'Rahmenverträge' },
]

watch(
  [() => session.value?.user.id, () => session.value?.access_token, () => permissions.value.join(','), retry],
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
          <NuxtLink to="/profile/contracts">
            <FileSignature class="size-4" aria-hidden="true" />
            Verträge
          </NuxtLink>
        </Button>
        <Button as-child variant="outline" size="sm" shape="pill">
          <NuxtLink to="/client/finance/accounting">
            <Wallet class="size-4" aria-hidden="true" />
            Finanzen
          </NuxtLink>
        </Button>
      </template>
    </PageHeader>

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
