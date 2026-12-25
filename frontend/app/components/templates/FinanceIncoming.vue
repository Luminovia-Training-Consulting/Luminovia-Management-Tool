<script setup lang="ts">
import { computed, ref, shallowRef, onMounted, onScopeDispose, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadCsv } from '~/lib/csv-export'
import { documentEndpoint, downloadIntakePdf, saveBlob } from '~/lib/document-download'
import { requestKey, runBounded, type Attempt } from '~/lib/finance-actions'
import { downloadDatevCsv } from '~/lib/finance-csv'
import { financeError, invoiceDate, type FinanceError, money } from '~/lib/finance'
import { intakeDecisionAllowed, reviewIntake } from '~/lib/finance-ledger'
import {
  accountingAmount,
  accountingCents,
  intakePageSchema,
  intakeStatuses,
  type IntakeRow,
  type IntakeDecision,
  type IntakeCursor,
} from '~/lib/finance-ledger-schema'
import type { FinanceRequest } from '~/lib/finance-routes'
import { invalidateDomainQueries, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import { portalCardClass } from '~/lib/tones'
import { abortSignalAny, abortSignalTimeout } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import PdfPreviewFrame from '~/components/molecules/PdfPreviewFrame.vue'
const props = defineProps<{ request: FinanceRequest }>()
const client = usePortal(),
  { session } = usePortalAuth(),
  config = useRuntimeConfig().public
const controller = new AbortController()
let previewController: AbortController | undefined
const copiedId = ref('')
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => {
  controller.abort()
  previewController?.abort()
  clearTimeout(copiedTimer)
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value)
})
const busy = ref(false),
  failure = ref<FinanceError>()
const filterOptions = ['all', ...intakeStatuses] as const
type IntakeFilter = (typeof filterOptions)[number]
const status = ref<IntakeFilter>('pending')
const onlyDifferences = ref(false)
const search = ref('')
const sortBy = ref<'date_desc' | 'date_asc' | 'amount_desc' | 'org_asc'>('date_desc')
const labels: Record<IntakeFilter, string> = {
  all: 'Alle',
  pending: 'Offen',
  approved: 'Freigegeben',
  rejected: 'Abgelehnt',
}
const statusItems: { label: string; value: IntakeFilter }[] = filterOptions.map((item) => ({
  label: labels[item],
  value: item,
}))
const sortItems: { label: string; value: 'date_desc' | 'date_asc' | 'amount_desc' | 'org_asc' }[] = [
  { label: 'Neueste zuerst', value: 'date_desc' },
  { label: 'Älteste zuerst', value: 'date_asc' },
  { label: 'Höchster Betrag', value: 'amount_desc' },
  { label: 'Unternehmen A–Z', value: 'org_asc' },
]
const rows = shallowRef<IntakeRow[]>([]),
  cursor = ref<IntakeCursor | null>(null)
const message = ref(''),
  errorText = ref(''),
  selected = ref(''),
  reason = ref(''),
  confirmed = ref(false)
const selectedIds = shallowRef<string[]>([])
const selectedSet = computed(() => new Set(selectedIds.value))
const bulkOpen = ref(false)
const bulkAction = ref<IntakeDecision>('approve')
const bulkReason = ref('')
const bulkConfirmed = ref(false)
const previewOpen = ref(false)
const previewRow = shallowRef<IntakeRow | null>(null)
const previewTitle = ref('')
const previewUrl = ref('')
const previewError = ref('')
const previewBusy = ref(false)
let attempt: Attempt | undefined

function rowDiffCents(row: IntakeRow): bigint {
  return accountingCents(row.total_amount) - accountingCents(row.accepted_amount)
}
function formatSignedCents(cents: bigint): string {
  return cents < 0n ? `-${accountingAmount(-cents)}` : accountingAmount(cents)
}
async function copyNumber(row: IntakeRow) {
  try {
    await navigator.clipboard.writeText(row.number)
    copiedId.value = row.id
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      if (copiedId.value === row.id) copiedId.value = ''
    }, 1800)
  } catch {
    copiedId.value = ''
  }
}

const filteredRows = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  const matched = rows.value.filter((row) => {
    if (onlyDifferences.value && rowDiffCents(row) === 0n) return false
    if (!term) return true
    return [row.organisation_name, row.number, row.difference_reason ?? '', row.review_reason ?? '']
      .join(' ')
      .toLocaleLowerCase('de')
      .includes(term)
  })
  return [...matched].sort((a, b) => {
    if (sortBy.value === 'date_asc') return a.issued_on.localeCompare(b.issued_on)
    if (sortBy.value === 'amount_desc') {
      const diff = accountingCents(b.total_amount) - accountingCents(a.total_amount)
      return diff > 0n ? 1 : diff < 0n ? -1 : 0
    }
    if (sortBy.value === 'org_asc') {
      return a.organisation_name.localeCompare(b.organisation_name, 'de')
    }
    return b.issued_on.localeCompare(a.issued_on)
  })
})
const selectedAllRows = computed(() => filteredRows.value.filter((row) => selectedSet.value.has(row.id)))
const pendingRows = computed(() =>
  filteredRows.value.filter((row) => row.status === 'pending' && Boolean(row.document_version_id)),
)
const selectedPendingRows = computed(() => pendingRows.value.filter((row) => selectedSet.value.has(row.id)))
const selectedTotals = computed(() => {
  const byCurrency = new Map<
    IntakeRow['currency'],
    { invoiced: bigint; accepted: bigint; difference: bigint }
  >()
  for (const row of selectedAllRows.value) {
    const entry = byCurrency.get(row.currency) ?? { invoiced: 0n, accepted: 0n, difference: 0n }
    const invoiced = accountingCents(row.total_amount)
    const accepted = accountingCents(row.accepted_amount)
    byCurrency.set(row.currency, {
      invoiced: entry.invoiced + invoiced,
      accepted: entry.accepted + accepted,
      difference: entry.difference + (invoiced - accepted),
    })
  }
  return [...byCurrency.entries()].map(([curr, sums]) => ({
    currency: curr,
    invoiced: accountingAmount(sums.invoiced),
    accepted: accountingAmount(sums.accepted),
    difference: formatSignedCents(sums.difference),
  }))
})

watch(rows, (next) => {
  const valid = new Set(next.map((row) => row.id))
  selectedIds.value = selectedIds.value.filter((id) => valid.has(id))
})

function reset(id = '') {
  selected.value = id
  confirmed.value = false
  reason.value = ''
  errorText.value = ''
}
function toggleSelect(id: string, checked: boolean) {
  const next = new Set(selectedIds.value)
  if (checked) next.add(id)
  else next.delete(id)
  selectedIds.value = [...next]
}
function selectAllLoaded() {
  selectedIds.value = filteredRows.value.map((row) => row.id)
}
function clearSelection() {
  selectedIds.value = []
}
function exportRowsCsv() {
  const targets = selectedAllRows.value.length ? selectedAllRows.value : filteredRows.value
  if (!targets.length) return
  downloadCsv(
    'luminovia-eingangspruefung.csv',
    [
      'Unternehmen',
      'Rechnungsnummer',
      'Status',
      'Ausgestellt',
      'Fällig',
      'Währung',
      'Rechnungsbetrag',
      'Vereinbarter Betrag',
      'Differenz',
      'Abweichung',
      'Prüfvermerk',
    ],
    targets.map((row) => [
      row.organisation_name,
      row.number,
      labels[row.status],
      row.issued_on,
      row.due_on,
      row.currency,
      row.total_amount,
      row.accepted_amount,
      formatSignedCents(rowDiffCents(row)),
      row.difference_reason ?? '',
      row.review_reason ?? '',
    ]),
  )
}
function exportRowsDatev() {
  const targets = selectedAllRows.value.length ? selectedAllRows.value : filteredRows.value
  if (!targets.length) return
  downloadDatevCsv(
    'luminovia-eingangspruefung-datev.csv',
    targets.map((row) => ({
      amount: row.total_amount,
      // Incoming invoice: Soll 3100 (Fremdleistungen) / Haben 70000 (Kreditor).
      debitCredit: 'S',
      currency: row.currency,
      documentDate: row.issued_on,
      reference: row.number,
      bookingText: `${row.organisation_name} ${row.number}`.trim(),
      account: '3100',
      contraAccount: '70000',
    })),
    { description: 'Eingangsrechnungen' },
  )
}
function exportRowsJson() {
  const targets = selectedAllRows.value.length ? selectedAllRows.value : filteredRows.value
  if (!targets.length) return
  saveBlob(
    new Blob([JSON.stringify(targets, null, 2)], { type: 'application/json;charset=utf-8' }),
    'luminovia-eingangspruefung.json',
  )
}
async function openPreview(row: IntakeRow) {
  if (!client || !session.value || !row.document_id || !row.document_version_id) return
  previewController?.abort()
  const ctrl = new AbortController()
  previewController = ctrl
  if (previewUrl.value) {
    URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = ''
  }
  previewRow.value = row
  previewTitle.value = `${row.organisation_name} · ${row.number}`
  previewError.value = ''
  previewBusy.value = true
  previewOpen.value = true
  try {
    const endpoint = documentEndpoint(config.supabaseUrl)
    const response = await fetch(endpoint, {
      method: 'POST',
      cache: 'no-store',
      credentials: 'omit',
      redirect: 'error',
      signal: abortSignalAny([ctrl.signal, controller.signal, abortSignalTimeout(120_000)]),
      headers: {
        'Content-Type': 'application/json',
        apikey: config.supabasePublishableKey,
        Authorization: 'Bearer ' + session.value.access_token,
      },
      body: JSON.stringify({
        action: 'download',
        id: row.document_id,
        version_id: row.document_version_id,
      }),
    })
    if (!response.ok) throw new Error('HTTP ' + response.status)
    const bytes = await response.blob()
    const header = await bytes.slice(0, 5).text()
    if (header !== '%PDF-') {
      if (!ctrl.signal.aborted) previewError.value = 'Die Datei ist keine gültige PDF-Vorschau.'
      return
    }
    if (!ctrl.signal.aborted && !controller.signal.aborted) {
      previewUrl.value = URL.createObjectURL(bytes.slice(0, bytes.size, 'application/pdf'))
    }
  } catch {
    if (!ctrl.signal.aborted && !controller.signal.aborted) {
      previewError.value = 'Die PDF-Vorschau konnte nicht geladen werden.'
    }
  } finally {
    if (previewController === ctrl) {
      previewController = undefined
      if (!ctrl.signal.aborted) previewBusy.value = false
    }
  }
}
function closePreview(open: boolean) {
  previewOpen.value = open
  if (!open) {
    previewController?.abort()
    previewController = undefined
    previewBusy.value = false
    previewRow.value = null
    if (previewUrl.value) {
      URL.revokeObjectURL(previewUrl.value)
      previewUrl.value = ''
    }
  }
}
async function load(append = false, forceRefresh = false) {
  if (busy.value) return
  busy.value = true
  failure.value = undefined
  message.value = ''
  reset()
  if (!append) {
    rows.value = []
    cursor.value = null
    selectedIds.value = []
  }
  try {
    const activeStatus = status.value
    const activeCursor = cursor.value
    const userId = session.value?.user.id
    const fetchPage = async () => {
      const access = z
        .object({ can_review_company_invoice_intakes: z.boolean() })
        .parse(await props.request('accounting_access'))
      if (!access.can_review_company_invoice_intakes) return { denied: true as const }
      const page = intakePageSchema.parse(
        await props.request('company_invoice_intakes', {
          p_organisation_id: null,
          p_status: activeStatus === 'all' ? null : activeStatus,
          p_before_submitted_at: activeCursor?.submitted_at ?? null,
          p_before_id: activeCursor?.id ?? null,
        }),
      )
      return { denied: false as const, page }
    }
    if (forceRefresh) invalidateDomainQueries('finance:incoming:')
    const result =
      !append && userId && !forceRefresh
        ? await swrPortalQuery(
            portalDomainKey(userId, `finance:incoming:${activeStatus}`),
            30_000,
            fetchPage,
            (fresh) => {
              if (controller.signal.aborted || status.value !== activeStatus || cursor.value) return
              if (fresh.denied) {
                failure.value = 'denied'
                rows.value = []
              } else {
                rows.value = fresh.page.items
                cursor.value = fresh.page.next_cursor
              }
            },
            controller.signal,
          )
        : await fetchPage()
    if (result.denied) {
      failure.value = 'denied'
      return
    }
    const { page } = result
    const merged = rows.value.concat(page.items)
    if (
      new Set(merged.map((row) => row.id)).size !== merged.length ||
      (activeStatus !== 'all' && merged.some((row) => row.status !== activeStatus)) ||
      (page.next_cursor && page.next_cursor.id === activeCursor?.id)
    )
      throw new Error('intake_scope_mismatch')
    rows.value = merged
    cursor.value = page.next_cursor
  } catch (error) {
    failure.value = financeError(error)
    rows.value = []
  } finally {
    busy.value = false
  }
}
function switchStatus(value?: unknown) {
  const next = filterOptions.find((item) => item === value)
  if (!next || busy.value) return
  status.value = next
  void load()
}
async function pdf(row: IntakeRow) {
  if (!client || !session.value || !row.document_id || !row.document_version_id || busy.value) return
  busy.value = true
  errorText.value = ''
  try {
    await downloadIntakePdf({
      client,
      config,
      session: session.value,
      signal: controller.signal,
      documentId: row.document_id,
      versionId: row.document_version_id,
      name: row.pdf_name || 'Rechnung.pdf',
    })
  } catch {
    errorText.value = 'Die eingereichte Datei konnte nicht geladen werden.'
  } finally {
    busy.value = false
  }
}
async function decide(row: IntakeRow, action: IntakeDecision) {
  if (
    busy.value ||
    selected.value !== row.id ||
    !intakeDecisionAllowed(row, action, reason.value, confirmed.value)
  )
    return
  busy.value = true
  message.value = ''
  errorText.value = ''
  try {
    attempt = requestKey([row.id, row.version, action, reason.value.trim()], attempt)
    const updated = await reviewIntake(props.request, row, action, reason.value, confirmed.value, attempt.key)
    invalidateDomainQueries('finance:incoming:', 'finance:')
    rows.value =
      status.value === 'all'
        ? rows.value.map((item) => (item.id === row.id ? updated : item))
        : rows.value.filter((item) => item.id !== row.id)
    reset()
    message.value =
      action === 'approve' ? 'Die Rechnung wurde im Rechnungsbuch erfasst.' : 'Die Rechnung wurde abgelehnt.'
  } catch (error) {
    if (financeError(error) === 'denied') {
      failure.value = 'denied'
      rows.value = []
    } else {
      reset()
      errorText.value = 'Entscheidung nicht bestätigt. Bitte vor einer erneuten Prüfung aktualisieren.'
    }
  } finally {
    busy.value = false
  }
}
function openBulkReview(action: IntakeDecision) {
  if (!selectedPendingRows.value.length || busy.value) return
  bulkAction.value = action
  bulkReason.value = ''
  bulkConfirmed.value = false
  bulkOpen.value = true
}
const canConfirmBulk = computed(() => {
  if (busy.value || !bulkConfirmed.value || !selectedPendingRows.value.length) return false
  if (bulkAction.value === 'reject' && bulkReason.value.trim().length < 5) return false
  return true
})
async function confirmBulk() {
  if (!canConfirmBulk.value) return
  const targets = [...selectedPendingRows.value]
  const action = bulkAction.value
  const text = bulkReason.value.trim()
  bulkOpen.value = false
  busy.value = true
  message.value = ''
  errorText.value = ''
  let ok = 0
  let skipped = 0
  let denied = false
  const failed: string[] = []
  const resolved = new Map<string, IntakeRow>()
  try {
    await runBounded(
      targets,
      4,
      async (row) => {
        if (denied || controller.signal.aborted) return
        if (!intakeDecisionAllowed(row, action, text, true)) {
          skipped++
          return
        }
        try {
          const updated = await reviewIntake(props.request, row, action, text, true, safeRandomUuid())
          resolved.set(row.id, updated)
          ok++
        } catch (error) {
          if (financeError(error) === 'denied') {
            denied = true
            failure.value = 'denied'
            rows.value = []
            return
          }
          failed.push(row.number)
        }
      },
      controller.signal,
    )
    if (denied) return
    if (resolved.size) {
      invalidateDomainQueries('finance:incoming:', 'finance:')
      rows.value =
        status.value === 'all'
          ? rows.value.map((item) => resolved.get(item.id) ?? item)
          : rows.value.filter((item) => !resolved.has(item.id))
    }
    if (ok > 0) {
      const suffix = skipped ? ` (${skipped} übersprungen)` : ''
      message.value =
        action === 'approve'
          ? `${ok} Rechnung(en) freigegeben${suffix}.`
          : `${ok} Rechnung(en) abgelehnt${suffix}.`
    } else if (skipped) {
      errorText.value = `${skipped} Rechnung(en) übersprungen (z. B. Begründung bei Abweichung nötig).`
    }
    if (failed.length) {
      errorText.value = `Nicht verarbeitet: ${failed.join(', ')}.`
    }
  } finally {
    busy.value = false
  }
}
function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv') exportRowsCsv()
  else if (format === 'datev') exportRowsDatev()
  else if (format === 'json') exportRowsJson()
}
onMounted(() => load())
</script>
<template>
  <section class="space-y-4" aria-label="Eingangsprüfung">
    <UCard :class="[portalCardClass({ accent: 'peach' }), 'rounded-2xl']" :ui="{ body: 'space-y-3 p-4' }">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h3 class="flex-1 font-display text-lg font-semibold tracking-tight">Eingangsprüfung</h3>
        <SearchField
          v-model="search"
          class="min-w-44 flex-1 basis-52"
          label="Eingangsrechnungen suchen"
          placeholder="Kunde oder Rechnungsnummer"
          maxlength="120"
        />
        <USelect
          class="max-w-52"
          :model-value="status"
          :items="statusItems"
          value-key="value"
          label-key="label"
          aria-label="Prüfstatus"
          :disabled="busy"
          @update:model-value="switchStatus"
        />
        <USelect
          v-model="sortBy"
          :items="sortItems"
          value-key="value"
          label-key="label"
          class="max-w-44"
          aria-label="Sortierung"
          :disabled="busy"
        />
        <UButton
          type="button"
          size="sm"
          :disabled="busy"
          :aria-pressed="onlyDifferences"
          :color="onlyDifferences ? 'primary' : 'neutral'"
          :variant="onlyDifferences ? 'soft' : 'outline'"
          :class="['rounded-full', onlyDifferences && 'ring-1 ring-inset ring-primary/25']"
          @click="onlyDifferences = !onlyDifferences"
        >
          Nur Abweichungen
        </UButton>
        <FinanceExportMenu
          :options="['csv', 'datev', 'json']"
          :label="selectedAllRows.length ? `Exportieren (${selectedAllRows.length})` : 'Exportieren'"
          :disabled="!filteredRows.length"
          @select="onExportSelect"
        />
        <UButton
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="busy"
          @click="load(false, true)"
        >
          Aktualisieren
        </UButton>
      </div>
      <div
        v-if="filteredRows.length"
        class="flex flex-wrap items-center gap-2 border-t border-hairline/80 pt-2.5"
      >
        <UCheckbox
          :model-value="filteredRows.length > 0 && selectedAllRows.length === filteredRows.length"
          :disabled="busy"
          :label="`Alle auswählen (${filteredRows.length})`"
          @update:model-value="$event === true ? selectAllLoaded() : clearSelection()"
        />
      </div>
    </UCard>
    <BulkSelectionBar
      :count="selectedAllRows.length"
      :total="filteredRows.length"
      :busy="busy"
      @select-all="selectAllLoaded"
      @clear="clearSelection"
    >
      <template v-if="selectedTotals.length">
        <UBadge
          v-for="sum in selectedTotals"
          :key="sum.currency"
          color="neutral"
          variant="outline"
          class="tabular-nums"
        >
          {{ sum.currency }} · Rechnungsbetrag {{ money(sum.invoiced, sum.currency) }} · Vereinbart
          {{ money(sum.accepted, sum.currency) }} · Differenz {{ money(sum.difference, sum.currency) }}
        </UBadge>
      </template>
      <template #actions>
        <UButton
          v-if="selectedPendingRows.length"
          size="sm"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="openBulkReview('approve')"
        >
          Freigeben ({{ selectedPendingRows.length }})
        </UButton>
        <UButton
          v-if="selectedPendingRows.length"
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="openBulkReview('reject')"
        >
          Ablehnen ({{ selectedPendingRows.length }})
        </UButton>
      </template>
    </BulkSelectionBar>
    <AsyncState v-if="failure" :state="failure" @retry="load()" />
    <template v-else>
      <UAlert v-if="message" color="success" variant="soft" role="status" :title="message" />
      <UAlert v-if="errorText" color="error" variant="soft" role="alert" :title="errorText" />
      <UCard
        v-for="row in filteredRows"
        :key="row.id"
        :class="[portalCardClass({ accent: 'peach' }), 'list-row-virtual rounded-2xl wrap-anywhere']"
        :ui="{ body: 'space-y-3 p-5' }"
      >
        <div class="flex flex-wrap items-center gap-2">
          <UCheckbox
            :model-value="selectedSet.has(row.id)"
            :disabled="busy"
            :aria-label="'Eingangsrechnung ' + row.number + ' auswählen'"
            @update:model-value="toggleSelect(row.id, $event === true)"
          />
          <h3 class="font-display font-semibold tracking-tight">
            {{ row.organisation_name }} · {{ row.number }}
          </h3>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            :icon="copiedId === row.id ? 'i-lucide-check' : 'i-lucide-copy'"
            class="size-7 min-h-0 rounded-full p-0"
            :aria-label="'Rechnungsnummer ' + row.number + ' kopieren'"
            @click="copyNumber(row)"
          />
          <UBadge
            :color="row.status === 'approved' ? 'success' : row.status === 'rejected' ? 'error' : 'warning'"
            variant="soft"
          >
            {{ labels[row.status] }}
          </UBadge>
        </div>
        <p class="text-sm text-muted">
          {{ invoiceDate(row.issued_on) }} · Fällig {{ invoiceDate(row.due_on) }}
        </p>
        <p class="tabular-nums">
          Rechnung {{ money(row.total_amount, row.currency) }} · Vereinbart
          {{ money(row.accepted_amount, row.currency) }}
        </p>
        <p v-if="row.difference_reason">Abweichung · {{ row.difference_reason }}</p>
        <p v-if="row.review_reason">Prüfung · {{ row.review_reason }}</p>
        <ul
          v-if="row.agreements.length"
          class="divide-y divide-hairline/80 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3 text-sm"
        >
          <li v-for="line in row.agreements" :key="line.claim_id" class="py-2 tabular-nums">
            {{ line.title }} · {{ money(line.accepted_charge, row.currency) }}
          </li>
        </ul>
        <div class="flex flex-wrap gap-2">
          <UButton
            v-if="row.document_id && row.document_version_id"
            color="neutral"
            variant="outline"
            icon="i-lucide-eye"
            class="rounded-full"
            :disabled="busy || previewBusy"
            @click="openPreview(row)"
          >
            PDF-Vorschau
          </UButton>
          <ExportButton
            v-if="row.document_id && row.document_version_id"
            format="pdf"
            class="rounded-full"
            :disabled="busy"
            @click="pdf(row)"
            >Eingereichte PDF</ExportButton
          >
          <UButton
            v-if="row.status === 'pending' && selected !== row.id"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="reset(row.id)"
          >
            Rechnung prüfen
          </UButton>
        </div>
        <div v-if="selected === row.id" class="space-y-3 border-t border-hairline/80 pt-3">
          <label class="grid gap-1 text-sm font-medium"
            >Begründung (bei Ablehnung oder Abweichung mindestens 5 Zeichen)<UTextarea
              v-model="reason"
              maxlength="1000"
              :disabled="busy"
          /></label>
          <UButton
            :aria-pressed="confirmed"
            :disabled="busy || !row.document_version_id"
            :color="confirmed ? 'primary' : 'neutral'"
            :variant="confirmed ? 'soft' : 'outline'"
            :class="['rounded-full whitespace-normal', confirmed && 'ring-1 ring-inset ring-primary/25']"
            @click="confirmed = !confirmed"
          >
            {{ confirmed ? 'Bestätigt · ' : '' }}PDF und Betrag geprüft
          </UButton>
          <div class="flex flex-wrap gap-2">
            <UButton
              color="primary"
              variant="solid"
              class="rounded-full"
              :disabled="busy || !intakeDecisionAllowed(row, 'approve', reason, confirmed)"
              @click="decide(row, 'approve')"
            >
              Rechnung freigeben
            </UButton>
            <UButton
              color="error"
              variant="solid"
              class="rounded-full"
              :disabled="busy || !intakeDecisionAllowed(row, 'reject', reason, confirmed)"
              @click="decide(row, 'reject')"
            >
              Rechnung ablehnen
            </UButton>
            <UButton color="neutral" variant="ghost" class="rounded-full" :disabled="busy" @click="reset()">
              Abbrechen
            </UButton>
          </div>
        </div>
      </UCard>
      <AsyncState v-if="!filteredRows.length && !cursor" :state="busy ? 'loading' : 'empty'" />
      <InfiniteSentinel v-if="cursor && !busy" @visible="load(true)" />
    </template>

    <UModal
      :open="bulkOpen"
      :title="bulkAction === 'approve' ? 'Eingangsrechnungen freigeben' : 'Eingangsrechnungen ablehnen'"
      :description="`${selectedPendingRows.length} ausgewählte Eingangsrechnung(en)`"
      :dismissible="!busy"
      @update:open="!busy && (bulkOpen = $event)"
    >
      <template #body>
        <div class="grid gap-3 text-sm">
          <label class="grid gap-1 font-medium">
            Begründung (bei Ablehnung oder Abweichung mindestens 5 Zeichen)
            <UTextarea v-model="bulkReason" maxlength="1000" :disabled="busy" />
          </label>
          <UCheckbox
            v-model="bulkConfirmed"
            :disabled="busy"
            label="PDF und Beträge der ausgewählten Rechnungen geprüft"
          />
        </div>
      </template>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="bulkOpen = false"
          >
            Abbrechen
          </UButton>
          <UButton
            :color="bulkAction === 'reject' ? 'error' : 'primary'"
            variant="solid"
            class="rounded-full"
            :disabled="!canConfirmBulk"
            @click="confirmBulk"
          >
            {{ bulkAction === 'approve' ? 'Jetzt freigeben' : 'Jetzt ablehnen' }}
          </UButton>
        </div>
      </template>
    </UModal>

    <UModal
      :open="previewOpen"
      :title="previewTitle || 'PDF-Vorschau'"
      description="Dokumentvorschau der ausgewählten Eingangsrechnung."
      :ui="{
        content: 'max-h-[min(92dvh,56rem)] w-[min(72rem,calc(100%-2rem))] max-w-none',
        body: 'min-h-0 flex-1 overflow-y-auto',
      }"
      @update:open="closePreview"
    >
      <template #body>
        <div class="grid gap-3">
          <UAlert v-if="previewError" color="error" variant="soft" role="alert" :title="previewError" />
          <p v-else-if="previewBusy" role="status" class="py-12 text-center text-sm text-muted">
            PDF-Vorschau wird geladen …
          </p>
          <!-- Omit sandbox because browsers disable their native PDF viewer inside sandboxed iframes; only verified %PDF- blobs reach this frame. -->
          <PdfPreviewFrame
            v-else-if="previewUrl"
            :src="previewUrl"
            :title="previewTitle"
            download-label="PDF herunterladen"
            fallback-message="Dein Browser unterstützt keine eingebettete PDF-Vorschau. Bitte lade die Datei herunter."
            height-class="h-[72dvh]"
            @download="previewRow && pdf(previewRow)"
          />
        </div>
      </template>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            v-if="previewError && previewRow && !previewBusy"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="busy"
            @click="pdf(previewRow)"
          >
            PDF herunterladen
          </UButton>
          <UButton color="primary" variant="solid" class="rounded-full" @click="closePreview(false)">
            Schließen
          </UButton>
        </div>
      </template>
    </UModal>
  </section>
</template>
