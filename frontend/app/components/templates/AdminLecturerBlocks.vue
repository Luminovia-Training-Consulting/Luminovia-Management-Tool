<script setup lang="ts">
import { computed, defineAsyncComponent, defineComponent, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import AdminAccess from '~/components/templates/AdminAccess.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  activeCompanyPage,
  companyFailure,
  companyLimit,
  type ActiveCompany,
  type CompanyContext,
} from '~/lib/company-directory'
import { downloadCsv } from '~/lib/csv-export'
import { deCollator } from '~/lib/format-cache'
import { scopedRpc } from '~/lib/scoped-rpc'

const CompanyRoster = defineAsyncComponent(() => import('~/components/templates/CompanyRoster.vue'))

const activeCtx = shallowRef<CompanyContext>()
const companies = shallowRef<ActiveCompany[]>([])
const selectedId = ref('')
const search = ref('')
const hasMore = ref(false)
const loading = ref(false)
const failure = ref<'denied' | 'unavailable'>()
let bridgeCtrl: AbortController | undefined

const filtered = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return companies.value
    .filter((row) =>
      [row.name, row.city, row.country, row.industry, ...(row.tags ?? [])].some((field) =>
        field?.toLocaleLowerCase('de').includes(term),
      ),
    )
    .sort((a, b) => deCollator.compare(a.name, b.name))
})

const selectedCompany = computed(() => companies.value.find((row) => row.id === selectedId.value))
const selectOptions = computed(() => {
  const current = selectedCompany.value
  if (!current || filtered.value.some((row) => row.id === current.id)) return filtered.value
  return [current, ...filtered.value]
})
const companySelectItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...selectOptions.value.map((company) => selectItem(company.name, company.id)),
])

function exportCompaniesCsv() {
  if (!filtered.value.length) return
  downloadCsv(
    'luminovia-unternehmen-dozentensperren.csv',
    ['Name', 'Ort', 'Land', 'Branche', 'ID'],
    filtered.value.map((row) => [row.name, row.city ?? '', row.country ?? '', row.industry ?? '', row.id]),
  )
}

async function loadCompanies(reset = false) {
  const ctx = activeCtx.value
  if (!ctx || loading.value || ctx.signal.aborted) return
  if (reset) {
    companies.value = []
    hasMore.value = false
    selectedId.value = ''
  }
  loading.value = true
  failure.value = undefined
  try {
    const after = companies.value.at(-1)?.id
    const page = activeCompanyPage(
      await scopedRpc(ctx, 'organisation_directory', {
        p_lookup: 'companies',
        active: true,
        after: after ?? null,
      }),
      after,
    )
    if (ctx.signal.aborted) return
    companies.value = [...companies.value, ...page]
    hasMore.value = page.length === companyLimit
    if (!selectedId.value && companies.value.length) selectedId.value = companies.value[0]!.id
  } catch (error) {
    if (ctx.signal.aborted) return
    failure.value = companyFailure(error)
    if (failure.value === 'denied') {
      companies.value = []
      hasMore.value = false
      selectedId.value = ''
    }
  } finally {
    if (!ctx.signal.aborted) loading.value = false
  }
}

function setContext(next: CompanyContext | undefined) {
  bridgeCtrl?.abort()
  bridgeCtrl = undefined
  companies.value = []
  selectedId.value = ''
  search.value = ''
  hasMore.value = false
  loading.value = false
  failure.value = undefined
  if (!next) {
    activeCtx.value = undefined
    return
  }
  bridgeCtrl = new AbortController()
  activeCtx.value = { ...next, signal: AbortSignal.any([bridgeCtrl.signal, next.signal]) }
  void loadCompanies(true)
}

onBeforeUnmount(() => {
  bridgeCtrl?.abort()
})

const CtxBridge = defineComponent({
  props: {
    ctx: { type: Object as () => CompanyContext, required: true },
  },
  setup(props) {
    watch(
      () => props.ctx,
      (value) => setContext(value),
      { immediate: true },
    )
    onBeforeUnmount(() => setContext(undefined))
    return () => null
  },
})
</script>
<template>
  <AdminAccess v-slot="{ ctx }">
    <CtxBridge :ctx="ctx" />
    <div class="grid min-w-0 gap-4">
      <PageHeader
        :level="2"
        accent="pink"
        compact
        title="Dozentensperren"
        description="Wähle ein aktives Unternehmen, um gesetzte Sperren (durch das Unternehmen oder die Verwaltung) einzusehen, aufzuheben oder neue Sperren zu setzen."
      >
        <template #actions>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="loading || !filtered.length"
            @click="exportCompaniesCsv"
          >
            CSV exportieren
          </UButton>
        </template>
      </PageHeader>
      <UCard :class="portalCardClass({ accent: 'pink' })" :ui="{ body: 'grid min-w-0 gap-4' }">
        <SearchField
          v-model="search"
          label="Aktive Unternehmen durchsuchen"
          placeholder="Name, Ort oder Branche"
          :disabled="loading && !companies.length"
        />
        <AsyncState v-if="failure" :state="failure" @retry="loadCompanies(true)" />
        <AsyncState v-else-if="loading && !companies.length" state="loading" variant="rows" />
        <AsyncState
          v-else-if="!companies.length"
          state="empty"
          message="Keine aktiven Unternehmen gefunden."
        />
        <template v-else>
          <div class="flex flex-wrap items-end gap-3">
            <label class="grid w-full gap-1 text-sm font-medium sm:min-w-60 sm:flex-1">
              Unternehmen
              <USelect
                :model-value="toSelectValue(selectedId)"
                :items="companySelectItems"
                value-key="value"
                label-key="label"
                class="w-full"
                :disabled="loading && !companies.length"
                @update:model-value="selectedId = fromSelectValue($event)"
              />
            </label>
          </div>
          <p
            class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground tabular-nums"
            aria-live="polite"
          >
            <span>{{ filtered.length }} von {{ companies.length }} geladen</span>
            <span v-if="loading && companies.length">· Weitere Unternehmen werden geladen…</span>
          </p>
          <InfiniteSentinel
            v-if="hasMore && !loading && !failure"
            :key="companies.length"
            @visible="loadCompanies()"
          />
          <p v-if="!filtered.length" class="text-sm text-muted-foreground">
            Keine passenden Unternehmen in der geladenen Auswahl.
          </p>
          <CompanyRoster
            v-if="activeCtx && selectedCompany"
            :key="selectedCompany.id"
            :ctx="activeCtx"
            :company="selectedCompany"
            :auto-load-blocks="true"
          />
        </template>
      </UCard>
    </div>
  </AdminAccess>
</template>
