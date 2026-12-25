import { computed, onMounted, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import { z } from 'zod'
import type { FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { financeError, type FinanceError } from '~/lib/finance'
import { requestKey, runBounded, type Attempt } from '~/lib/finance-actions'
import { downloadDatevCsv } from '~/lib/finance-csv'
import { intakeDecisionAllowed, reviewIntake } from '~/lib/finance-ledger'
import {
  accountingAmount,
  accountingCents,
  intakePageSchema,
  intakeStatuses,
  type IntakeCursor,
  type IntakeDecision,
  type IntakeRow,
} from '~/lib/finance-ledger-schema'
import type { FinanceRequest } from '~/lib/finance-routes'
import { invalidateDomainQueries, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'

export const INTAKE_FILTER_OPTIONS = ['all', ...intakeStatuses] as const
export type IntakeFilter = (typeof INTAKE_FILTER_OPTIONS)[number]
export type IntakeSort = 'date_desc' | 'date_asc' | 'amount_desc' | 'org_asc'

export const INTAKE_STATUS_LABELS: Record<IntakeFilter, string> = {
  all: 'Alle',
  pending: 'Offen',
  approved: 'Freigegeben',
  rejected: 'Abgelehnt',
}

export const INTAKE_STATUS_ITEMS: { label: string; value: IntakeFilter }[] = INTAKE_FILTER_OPTIONS.map(
  (item) => ({ label: INTAKE_STATUS_LABELS[item], value: item }),
)

export const INTAKE_SORT_ITEMS: { label: string; value: IntakeSort }[] = [
  { label: 'Neueste zuerst', value: 'date_desc' },
  { label: 'Älteste zuerst', value: 'date_asc' },
  { label: 'Höchster Betrag', value: 'amount_desc' },
  { label: 'Unternehmen A–Z', value: 'org_asc' },
]

export interface UseFinanceIncomingOptions {
  request: () => FinanceRequest
  userId: ComputedRef<string | undefined>
  signal: AbortSignal
}

function rowDiffCents(row: IntakeRow): bigint {
  return accountingCents(row.total_amount) - accountingCents(row.accepted_amount)
}

function formatSignedCents(cents: bigint): string {
  return cents < 0n ? `-${accountingAmount(-cents)}` : accountingAmount(cents)
}

export function useFinanceIncoming(options: UseFinanceIncomingOptions) {
  const { request, userId, signal } = options
  const copiedId = ref('')
  let copiedTimer: ReturnType<typeof setTimeout> | undefined
  onScopeDispose(() => {
    clearTimeout(copiedTimer)
  })

  const busy = ref(false)
  const failure = ref<FinanceError>()
  const status = ref<IntakeFilter>('pending')
  const onlyDifferences = ref(false)
  const search = ref('')
  const sortBy = ref<IntakeSort>('date_desc')
  const rows = shallowRef<IntakeRow[]>([])
  const cursor = ref<IntakeCursor | null>(null)
  const message = ref('')
  const errorText = ref('')
  const selected = ref('')
  const reason = ref('')
  const confirmed = ref(false)
  const selectedIds = shallowRef<string[]>([])
  const selectedSet = computed(() => new Set(selectedIds.value))
  const bulkOpen = ref(false)
  const bulkAction = ref<IntakeDecision>('approve')
  const bulkReason = ref('')
  const bulkConfirmed = ref(false)
  let attempt: Attempt | undefined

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
        INTAKE_STATUS_LABELS[row.status],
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
      const uid = userId.value
      const fetchPage = async () => {
        const rpc = request()
        const access = z
          .object({ can_review_company_invoice_intakes: z.boolean() })
          .parse(await rpc('accounting_access'))
        if (!access.can_review_company_invoice_intakes) return { denied: true as const }
        const page = intakePageSchema.parse(
          await rpc('company_invoice_intakes', {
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
        !append && uid && !forceRefresh
          ? await swrPortalQuery(
              portalDomainKey(uid, `finance:incoming:${activeStatus}`),
              30_000,
              fetchPage,
              (fresh) => {
                if (signal.aborted || status.value !== activeStatus || cursor.value) return
                if (fresh.denied) {
                  failure.value = 'denied'
                  rows.value = []
                } else {
                  rows.value = fresh.page.items
                  cursor.value = fresh.page.next_cursor
                }
              },
              signal,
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
    const next = INTAKE_FILTER_OPTIONS.find((item) => item === value)
    if (!next || busy.value) return
    status.value = next
    void load()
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
      const updated = await reviewIntake(request(), row, action, reason.value, confirmed.value, attempt.key)
      invalidateDomainQueries('finance:incoming:', 'finance:')
      rows.value =
        status.value === 'all'
          ? rows.value.map((item) => (item.id === row.id ? updated : item))
          : rows.value.filter((item) => item.id !== row.id)
      reset()
      message.value =
        action === 'approve'
          ? 'Die Rechnung wurde im Rechnungsbuch erfasst.'
          : 'Die Rechnung wurde abgelehnt.'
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
          if (denied || signal.aborted) return
          if (!intakeDecisionAllowed(row, action, text, true)) {
            skipped++
            return
          }
          try {
            const updated = await reviewIntake(request(), row, action, text, true, safeRandomUuid())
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
        signal,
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

  return {
    busy,
    failure,
    status,
    onlyDifferences,
    search,
    sortBy,
    cursor,
    message,
    errorText,
    selected,
    reason,
    confirmed,
    selectedSet,
    bulkOpen,
    bulkAction,
    bulkReason,
    bulkConfirmed,
    copiedId,
    filteredRows,
    selectedAllRows,
    selectedPendingRows,
    selectedTotals,
    canConfirmBulk,
    copyNumber,
    reset,
    toggleSelect,
    selectAllLoaded,
    clearSelection,
    load,
    switchStatus,
    decide,
    openBulkReview,
    confirmBulk,
    onExportSelect,
  }
}
