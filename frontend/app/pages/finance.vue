<script setup lang="ts">
import { RefreshCw, SlidersHorizontal } from 'lucide-vue-next'
import { computed, onMounted, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceInvoiceRow from '~/components/molecules/FinanceInvoiceRow.vue'
import FinanceTotals from '~/components/organisms/FinanceTotals.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  financeModes,
  financeCurrencies,
  financeStatuses,
  financeError,
  financeOverview,
  invoicePage,
  invoiceRequest,
  type FinanceMode,
  type FinanceError,
  type FinanceOverview,
  type FinanceInvoice,
  type FinanceCursor,
  type FinanceFilters,
} from '~/lib/finance'

const client = usePortal()
const { authenticated, permissions, session } = usePortalAuth()
const actor = computed(() => (authenticated.value ? session.value?.user.id : undefined))
const scope = computed(() => JSON.stringify([actor.value, permissions.value]))
const modes = ref<FinanceMode[]>([])
const mode = ref<FinanceMode>('personal')
const failure = ref<FinanceError>()
const overview = shallowRef<FinanceOverview>()
const invoices = shallowRef<FinanceInvoice[]>([])
const cursor = ref<FinanceCursor | null>(null)
const loading = ref(false)
const initial = { search: '', status: '', currency: '' }
const fields = reactive({ ...initial })
let filters: FinanceFilters = initial
let directory: AbortController | undefined
let history: AbortController | undefined
let checkedAt = 0

function reset() {
  directory?.abort()
  history?.abort()
  overview.value = undefined
  invoices.value = []
  modes.value = []
  failure.value = undefined
  cursor.value = null
  loading.value = false
}

function fail(error: unknown) {
  reset()
  failure.value = financeError(error)
}

async function loadHistory(append = false) {
  const owner = actor.value
  const current = mode.value
  if (!owner || !client || !modes.value.includes(current)) return
  history?.abort()
  history = new AbortController()
  const { signal } = history
  loading.value = true
  if (!append) {
    filters = { ...fields }
    invoices.value = []
    cursor.value = null
  }
  try {
    const { data, error } = await client
      .rpc('invoice_history', invoiceRequest(current, filters, cursor.value))
      .abortSignal(signal)
    if (signal.aborted) return
    if (error) throw error
    const page = invoicePage(data, owner, current, invoices.value)
    invoices.value = [...invoices.value, ...page.items]
    cursor.value = page.next_cursor
  } catch (error) {
    if (!signal.aborted) fail(error)
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

async function refresh(requested?: FinanceMode) {
  reset()
  checkedAt = Date.now()
  const owner = actor.value
  if (!client || !owner) {
    failure.value = 'denied'
    return
  }
  directory = new AbortController()
  const { signal } = directory
  try {
    const [roles, access] = await Promise.all([
      client.rpc('session_directory', { p_lookup: 'roles', user: owner }).abortSignal(signal),
      client.rpc('commercial_access').abortSignal(signal),
    ])
    if (signal.aborted) return
    if (roles.error || access.error) throw roles.error ?? access.error
    const allowed = financeModes(roles.data, access.data, permissions.value)
    const current = requested ?? allowed[0]
    if (!current || !allowed.includes(current)) {
      failure.value = 'denied'
      return
    }
    modes.value = allowed
    mode.value = current
    void loadHistory()
    const { data, error } = await client
      .rpc('invoice_history_overview', { p_all: current === 'staff' })
      .abortSignal(signal)
    if (signal.aborted) return
    if (error) throw error
    overview.value = financeOverview(data)
  } catch (error) {
    if (!signal.aborted) fail(error)
  }
}

function openMode(next?: FinanceMode) {
  Object.assign(fields, initial)
  void refresh(next)
}
watch(scope, () => openMode(), { immediate: true, flush: 'sync' })
function focus() {
  if (actor.value && Date.now() - checkedAt > 30_000) void refresh(mode.value)
}
onMounted(() => window.addEventListener('focus', focus))
onScopeDispose(() => {
  window.removeEventListener('focus', focus)
  directory?.abort()
  history?.abort()
})
</script>

<template>
  <AsyncState v-if="failure" :state="failure" @retry="refresh(mode)" />
  <AsyncState v-else-if="!overview" state="loading" />
  <div v-else class="space-y-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <h2 class="text-lg font-semibold">
        {{ mode === 'personal' ? 'Meine Rechnungen' : 'Alle Rechnungen' }}
      </h2>
      <div class="flex flex-wrap items-center gap-2">
        <template v-if="modes.length > 1">
          <Button
            v-for="item in modes"
            :key="item"
            size="sm"
            :variant="item === mode ? 'default' : 'outline'"
            :aria-pressed="item === mode"
            @click="openMode(item)"
          >
            {{ item === 'personal' ? 'Eigene' : 'Verwaltung' }}
          </Button>
        </template>
        <Button size="icon" variant="ghost" aria-label="Rechnungen aktualisieren" @click="refresh(mode)"
          ><RefreshCw aria-hidden="true"
        /></Button>
      </div>
    </header>
    <FinanceTotals :overview="overview" />
    <Card class="overflow-hidden p-0">
      <form
        class="grid gap-2 border-b p-4 sm:grid-cols-2 xl:grid-cols-[1fr_auto_auto_auto]"
        @submit.prevent="loadHistory()"
      >
        <SearchField
          v-model="fields.search"
          label="Rechnungen durchsuchen"
          placeholder="Nummer, Name oder Notiz"
          maxlength="160"
        />
        <Select v-model="fields.status" aria-label="Rechnungsstatus">
          <option value="">Alle Status</option>
          <option v-for="(label, value) in financeStatuses" :key="value" :value="value">{{ label }}</option>
        </Select>
        <Select v-model="fields.currency" aria-label="Währung">
          <option value="">Alle Währungen</option>
          <option v-for="code in financeCurrencies" :key="code" :value="code">{{ code }}</option>
        </Select>
        <Button type="submit" :disabled="loading"><SlidersHorizontal aria-hidden="true" />Filtern</Button>
      </form>
      <ul class="divide-y">
        <FinanceInvoiceRow
          v-for="item in invoices"
          :key="item.id"
          :invoice="item"
          :staff="mode === 'staff'"
        />
      </ul>
      <AsyncState v-if="loading" state="loading" />
      <AsyncState v-else-if="!invoices.length" state="empty" message="Keine passenden Rechnungen." />
      <footer v-else-if="cursor" class="flex justify-center border-t p-3">
        <Button variant="outline" @click="loadHistory(true)">Weitere Rechnungen laden</Button>
      </footer>
    </Card>
  </div>
</template>
