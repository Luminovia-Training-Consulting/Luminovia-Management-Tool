<script setup lang="ts">
import FinanceExpenses from '~/components/templates/FinanceExpenses.vue'
import FinanceReviews from '~/components/templates/FinanceReviews.vue'
import { useInstallation } from '~/composables/useInstallation'
import { financeWorkspaceAccess, financeRoots, financeSections } from '~/lib/finance-routes'
import FinanceSeries from '~/components/templates/FinanceSeries.vue'
import FinanceNavigation from '~/components/organisms/FinanceNavigation.vue'
import { voidPayment } from '~/lib/finance-actions'
import { jobId } from '~/lib/jobs'
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { sessionRequest } from '~/lib/order-request'
import { downloadCourseDocument } from '~/lib/document-download'
import { reconciliation } from '~/lib/finance-assignment'
import {
  earningRequest,
  parseEarnings,
  parsePayments,
  type Payment,
  type Earning,
} from '~/lib/finance-details'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import FinanceEarnings from '~/components/organisms/FinanceEarnings.vue'
import FinanceReconciliation from '~/components/organisms/FinanceReconciliation.vue'
import { RefreshCw, SlidersHorizontal } from 'lucide-vue-next'
import { computed, onMounted, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceActionPanel from '~/components/templates/FinanceActionPanel.vue'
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
  linkedInvoice,
  invoiceRequest,
  type FinanceMode,
  type FinanceError,
  type FinanceOverview,
  type FinanceInvoice,
  type FinanceCursor,
  type FinanceFilters,
} from '~/lib/finance'

const rolesForNavigation = ref<string[]>([])
const route = useRoute()
const router = useRouter()
const config = useRuntimeConfig().public
const installation = useInstallation()
const lms = computed(() => installation.capabilities.value?.lms === true)
const client = usePortal()
const { authenticated, permissions, session } = usePortalAuth()
const actor = computed(() => (authenticated.value ? session.value?.user.id : undefined))
const scope = computed(() => JSON.stringify([actor.value, permissions.value]))
const creatingInvoice = computed(
  () => route.query.invoice === 'new' && route.query.reviewInvoice === undefined,
)
const linked = computed(() =>
  route.query.reviewInvoice !== undefined
    ? route.query.reviewInvoice
    : route.query.invoice === 'new'
      ? undefined
      : route.query.invoice,
)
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

const earnings = shallowRef<Earning[]>([])
const earningsOpen = ref(false)
const earningsError = ref<FinanceError>()
const earningsLoading = ref(false)
let earningController: AbortController | undefined
const reconciling = shallowRef<Earning>()
const reconciliationReport = shallowRef<Awaited<ReturnType<typeof reconciliation>>>()
const reconciliationLoading = ref(false)
const reconciliationError = ref<FinanceError>()
const confirmationBusy = ref(false)
const confirmationError = ref('')
let reconciliationController: AbortController | undefined
let confirmationController: AbortController | undefined
const canSubmit = ref(false)
const series = ref<string>()
function closeSeries() {
  series.value = undefined
  if (route.query.series !== undefined)
    void router.replace({ query: { ...route.query, series: undefined }, hash: route.hash })
}
function seriesSaved(message: string) {
  const linked = route.query.series !== undefined
  closeSeries()
  if (linked) saved.value = message
  else receipt(message)
}
const panel = ref<string>()
const saved = ref('')
function closePanel() {
  panel.value = undefined
  if (route.query.invoice === 'new')
    void router.replace({ query: { ...route.query, invoice: undefined }, hash: route.hash })
}
function closeReconciliation() {
  reconciliationController?.abort()
  reconciling.value = undefined
  reconciliationReport.value = undefined
  reconciliationError.value = undefined
  reconciliationLoading.value = false
}
function receipt(message: string) {
  const wasNew = route.query.invoice === 'new'
  panel.value = undefined
  saved.value = message
  if (wasNew) void router.replace({ query: { ...route.query, invoice: undefined }, hash: route.hash })
  else void refresh(mode.value)
}
watch(
  [scope, session],
  () => {
    saved.value = ''
  },
  { flush: 'sync' },
)
const selectedInvoice = ref('')
const payments = shallowRef<Payment[]>([])
const paymentError = ref<FinanceError>()
const paymentLoading = ref(false)
let paymentController: AbortController | undefined
const reversing = ref(false)
const reverseError = ref(false)
async function reverse(item: FinanceInvoice, payment: Payment, reason: string) {
  const signal = paymentController?.signal
  if (
    !signal ||
    signal.aborted ||
    reversing.value ||
    !client ||
    !session.value ||
    !authenticated.value ||
    mode.value !== 'staff' ||
    selectedInvoice.value !== item.id ||
    !payments.value.includes(payment)
  )
    return
  reversing.value = true
  reverseError.value = false
  try {
    await voidPayment(
      { client, session: session.value, permissions: permissions.value, signal },
      item,
      payment,
      reason,
    )
    if (!signal.aborted) receipt('Zahlung storniert.')
  } catch (error) {
    if (!signal.aborted) {
      if (financeError(error) === 'denied') fail(error)
      else reverseError.value = true
    }
  } finally {
    if (!signal.aborted) reversing.value = false
  }
}
function clearPayments() {
  reversing.value = reverseError.value = false
  paymentController?.abort()
  selectedInvoice.value = ''
  payments.value = []
  paymentError.value = undefined
  paymentLoading.value = false
}
async function showPayments(invoice: FinanceInvoice, retry = false) {
  const owner = session.value
  if (
    reversing.value ||
    !owner ||
    !client ||
    !modes.value.includes(mode.value) ||
    !invoices.value.includes(invoice)
  )
    return
  const close = !retry && selectedInvoice.value === invoice.id
  clearPayments()
  if (close) return
  selectedInvoice.value = invoice.id
  paymentController = new AbortController()
  const { signal } = paymentController
  paymentLoading.value = true
  try {
    const data = await sessionRequest(client, owner, 'invoice_payments', { p_invoice_id: invoice.id }, signal)
    if (!signal.aborted) payments.value = parsePayments(data, invoice)
  } catch (error) {
    if (!signal.aborted) paymentError.value = financeError(error)
  } finally {
    if (!signal.aborted) paymentLoading.value = false
  }
}
async function loadEarnings() {
  const owner = session.value
  if (!owner || !client || !modes.value.includes(mode.value)) return
  const claim = route.query.claim
  const current = mode.value
  earningController?.abort()
  earningController = new AbortController()
  const { signal } = earningController
  earningsOpen.value = true
  earnings.value = []
  earningsError.value = undefined
  earningsLoading.value = true
  try {
    const data = await sessionRequest(
      client,
      owner,
      'finance_earnings_snapshot',
      earningRequest(current, claim),
      signal,
    )
    if (!signal.aborted) earnings.value = parseEarnings(data, owner.user.id, current, claim)
  } catch (error) {
    if (!signal.aborted) earningsError.value = financeError(error)
  } finally {
    if (!signal.aborted) earningsLoading.value = false
  }
}
async function openReconciliation(row: Earning) {
  const owner = session.value
  if (!owner || !client || !authenticated.value || !modes.value.includes(mode.value)) return
  if (mode.value === 'staff') {
    reconciliationController?.abort()
    reconciliationController = new AbortController()
    const { signal } = reconciliationController
    reconciling.value = row
    reconciliationReport.value = undefined
    reconciliationError.value = undefined
    reconciliationLoading.value = true
    try {
      const report = await reconciliation(
        (method, args) => sessionRequest(client, owner, method, args, signal),
        row.claim_id,
      )
      if (!signal.aborted) reconciliationReport.value = report
    } catch (error) {
      if (!signal.aborted) reconciliationError.value = financeError(error)
    } finally {
      if (!signal.aborted) reconciliationLoading.value = false
    }
    return
  }
  confirmationController?.abort()
  confirmationController = new AbortController()
  const { signal } = confirmationController
  confirmationBusy.value = true
  confirmationError.value = ''
  try {
    const locale =
      typeof navigator !== 'undefined' && navigator.language.toLowerCase().startsWith('en') ? 'en' : 'de'
    await downloadCourseDocument({
      client,
      session: owner,
      config,
      signal,
      name:
        locale === 'de'
          ? 'luminovia-auftragsbestaetigung.pdf'
          : 'luminovia-assignment-confirmation.pdf',
      courseDocument: { kind: 'assignment_confirmation', id: row.claim_id, locale },
    })
  } catch {
    if (!signal.aborted) confirmationError.value = 'Die Auftragsbestätigung ist nicht verfügbar.'
  } finally {
    if (!signal.aborted) confirmationBusy.value = false
  }
}
function reset() {
  panel.value = undefined
  series.value = undefined
  closeReconciliation()
  confirmationController?.abort()
  confirmationBusy.value = false
  confirmationError.value = ''
  canSubmit.value = false
  clearPayments()
  earningController?.abort()
  earnings.value = []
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
  if (!owner || !client || !modes.value.includes(current) || (append && (!cursor.value || loading.value)))
    return
  history?.abort()
  history = new AbortController()
  const { signal } = history
  loading.value = true
  if (!append) {
    clearPayments()
    filters = { ...fields }
    invoices.value = []
    cursor.value = null
  }
  try {
    if (!session.value) return
    if (linked.value !== undefined) {
      const id = jobId(linked.value)
      if (!id) return
      const result = await sessionRequest(
        client,
        session.value,
        'invoice_record',
        { p_all: current === 'staff', p_invoice_id: id },
        signal,
      )
      if (!signal.aborted) invoices.value = linkedInvoice(result, owner, current, id)
      return
    }
    const data = await sessionRequest(
      client,
      session.value,
      'invoice_history',
      invoiceRequest(current, filters, cursor.value),
      signal,
    )
    if (signal.aborted) return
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
  const ownSession = session.value
  if (!client || !owner || !ownSession) {
    failure.value = 'denied'
    return
  }
  directory = new AbortController()
  const { signal } = directory
  try {
    const [roles, access] = await Promise.all([
      sessionRequest(client, ownSession, 'session_directory', { p_lookup: 'roles', user: owner }, signal),
      sessionRequest(client, ownSession, 'commercial_access', {}, signal),
    ])
    if (signal.aborted) return
    const allowed = financeModes(roles, access, permissions.value)
    if (
      (!allowed.length && !requested && route.path === '/finance' && route.query.claim === undefined) ||
      (route.path === '/admin/finance' &&
        !allowed.includes('staff') &&
        route.query.reviewInvoice === undefined &&
        route.query.reviewRequest === undefined)
    ) {
      const workspace = financeWorkspaceAccess(roles, permissions.value)
      const target = route.path === '/finance' && workspace.company.accounting ? 'company' : 'staff'
      const section = (['accounting', 'incoming', 'analytics', 'learning'] as const).find(
        (key) => workspace[target][key],
      )
      if (section) {
        await router.replace({
          path: financeRoots[target] + financeSections[section],
          query: route.query,
          hash: route.hash,
        })
        return
      }
    }
    const current = requested ?? allowed[0]
    if (!current || !allowed.includes(current)) {
      failure.value = 'denied'
      return
    }
    canSubmit.value = current === 'personal' && access?.can_submit_invoice === true
    rolesForNavigation.value = roles
    modes.value = allowed
    mode.value = current
    if (current === 'personal' && creatingInvoice.value && canSubmit.value) panel.value = 'new'
    if (current === 'staff' && route.query.series !== undefined && linked.value === undefined)
      series.value = jobId(route.query.series)
    void loadHistory()
    if (earningsOpen.value || route.query.claim !== undefined) void loadEarnings()
    const data = await sessionRequest(
      client,
      ownSession,
      'invoice_history_overview',
      { p_all: current === 'staff' },
      signal,
    )
    if (signal.aborted) return
    overview.value = financeOverview(data)
  } catch (error) {
    if (!signal.aborted) fail(error)
  }
}

function openMode(next?: FinanceMode) {
  Object.assign(fields, initial)
  void refresh(next)
}
function switchMode(next: FinanceMode) {
  void router.replace({
    path: next === 'staff' ? '/admin/finance' : '/finance',
    query: {
      ...route.query,
      mode: next,
      series: undefined,
      claim: undefined,
      earnings: undefined,
      invoice: undefined,
      reviewInvoice: undefined,
      reviewRequest: undefined,
    },
  })
}
watch(
  [
    scope,
    session,
    () => route.path,
    () => route.query.series,
    () => route.query.mode,
    () => route.query.claim,
    () => route.query.earnings,
    () => route.query.invoice,
    () => route.query.reviewInvoice,
    () => route.query.reviewRequest,
  ],
  () => {
    earningsOpen.value = route.query.claim !== undefined || route.query.earnings === 'all'
    openMode(
      route.path === '/admin/finance' ||
        route.query.reviewInvoice !== undefined ||
        route.query.reviewRequest !== undefined ||
        route.query.series !== undefined
        ? 'staff'
        : route.query.invoice !== undefined
          ? 'personal'
          : route.query.mode === 'staff'
            ? 'staff'
            : route.query.mode === 'personal' || route.query.claim !== undefined
              ? 'personal'
              : undefined,
    )
  },
  { immediate: true, flush: 'sync' },
)
function focus() {
  if (
    !reversing.value &&
    !series.value &&
    !panel.value &&
    !reconciling.value &&
    !confirmationBusy.value &&
    actor.value &&
    Date.now() - checkedAt > 30_000
  )
    void refresh(mode.value)
}
onMounted(() => window.addEventListener('focus', focus))
onScopeDispose(() => {
  clearPayments()
  earningController?.abort()
  reconciliationController?.abort()
  confirmationController?.abort()
  window.removeEventListener('focus', focus)
  directory?.abort()
  history?.abort()
})
</script>

<template>
  <AsyncState v-if="failure" :state="failure" @retry="refresh(mode)" />
  <AsyncState v-else-if="!overview" state="loading" />
  <div v-else class="space-y-5">
    <FinanceNavigation
      :learning="lms"
      :scope="mode"
      :roles="rolesForNavigation"
      :permissions="permissions"
      section="overview"
    />
    <header class="flex flex-wrap items-center justify-between gap-3">
      <h2 class="text-lg font-semibold">
        {{ mode === 'personal' ? 'Meine Rechnungen' : 'Alle Rechnungen' }}
      </h2>
      <div class="flex flex-wrap items-center gap-2">
        <Button v-if="canSubmit" @click="panel = 'new'">Rechnung einreichen</Button>
        <template v-if="modes.length > 1">
          <Button
            v-for="item in modes"
            :key="item"
            size="sm"
            :variant="item === mode ? 'default' : 'outline'"
            :aria-pressed="item === mode"
            @click="switchMode(item)"
          >
            {{ item === 'personal' ? 'Eigene' : 'Verwaltung' }}
          </Button>
        </template>
        <Button size="icon" variant="ghost" aria-label="Rechnungen aktualisieren" @click="refresh(mode)"
          ><RefreshCw aria-hidden="true"
        /></Button>
      </div>
    </header>
    <p v-if="saved" role="status" class="text-sm">{{ saved }}</p>
    <FinanceSeries
      v-if="series"
      :mode="mode"
      :claim="mode === 'staff' ? series : undefined"
      :can-submit="canSubmit"
      @close="closeSeries"
      @saved="seriesSaved"
    />
    <FinanceActionPanel
      v-if="panel"
      :mode="mode"
      :invoice-id="panel === 'new' ? undefined : panel"
      :claim="jobId(route.query.claim)"
      @close="closePanel"
      @saved="receipt"
    />
    <PanelDrawer
      :open="!!reconciling"
      title="Auftrag abrechnen und abgleichen"
      :description="reconciling?.title"
      @update:open="!$event && closeReconciliation()"
    >
      <FinanceReconciliation
        :report="reconciliationReport"
        :loading="reconciliationLoading"
        :failure="reconciliationError"
        @retry="reconciling && openReconciliation(reconciling)"
      />
    </PanelDrawer>
    <FinanceTotals :overview="overview" />
    <Button v-if="mode === 'personal'" variant="outline" @click="series = 'personal'"
      >Teil- und Schlussrechnungen</Button
    >
    <FinanceExpenses v-if="mode === 'staff' || canSubmit" :key="mode" :mode="mode" />
    <FinanceReviews
      v-if="mode === 'staff' || canSubmit"
      :mode="mode"
      :linked="route.query.reviewRequest"
      @clear="switchMode(mode)"
    />
    <p v-if="confirmationBusy" role="status" class="text-sm">Auftragsbestätigung wird geladen …</p>
    <p v-if="confirmationError" role="alert" class="text-sm text-destructive">{{ confirmationError }}</p>
    <Button v-if="!earningsOpen" variant="outline" @click="loadEarnings()">Honorare anzeigen</Button>
    <FinanceEarnings
      v-else
      :rows="earnings"
      :loading="earningsLoading"
      :failure="earningsError"
      :staff="mode === 'staff'"
      :linked="route.query.claim !== undefined"
      @retry="loadEarnings()"
      @reconcile="openReconciliation"
      @series="series = $event"
      @clear="router.replace({ query: { ...route.query, claim: undefined, mode, earnings: 'all' } })"
    />
    <Card class="overflow-hidden p-0">
      <div v-if="linked !== undefined" class="flex flex-wrap items-center justify-between gap-2 border-b p-4">
        <h2 class="font-semibold">Verlinkte Rechnung</h2>
        <Button variant="link" @click="switchMode(mode)">Alle Rechnungen</Button>
      </div>
      <form
        v-else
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
          :open="selectedInvoice === item.id"
          :payments="payments"
          :failure="paymentError"
          :loading="paymentLoading"
          :reversing="reversing"
          :reverse-error="reverseError"
          @reverse="(payment, reason) => reverse(item, payment, reason)"
          @inspect="panel = item.id"
          @payments="showPayments(item)"
          @retry="showPayments(item, true)"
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
