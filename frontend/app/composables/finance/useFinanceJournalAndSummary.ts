import { computed, onScopeDispose, ref, shallowRef, type ComputedRef, type Ref } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { saveBlob } from '~/lib/document-download'
import { financeCurrencies, financeError, type FinanceError, type FinanceMode } from '~/lib/finance'
import { journalDownload, readJournal } from '~/lib/finance-journal'
import { accountingAmount, accountingCents } from '~/lib/finance-ledger-schema'
import { sessionRequest } from '~/lib/order-request'
import { invalidateDomainQueries, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import { scopedRpc, type ScopedRpc } from '~/lib/scoped-rpc'
import {
  filterSettlementJournal,
  type SettlementJournalFile,
  type SettlementJournalFilter,
} from '../../../shared/finance/settlement-journal'
import {
  settlementJournalPeriodSchema,
  type SettlementJournal,
} from '../../../shared/finance/settlement-journal-schema'
import type { DashboardFinancialSummaryRow } from '../../../shared/generated/rust'

const summarySchema = z.array(
  z.object({
    kind: z.enum(['platform', 'client', 'lecturer']),
    currency: z.enum(financeCurrencies),
    amount: z.number(),
    accepted_gross: z.number().nullable(),
    organisation_id: z.string().nullable(),
    organisation_name: z.string().nullable(),
  }),
)
type SummaryRow = z.infer<typeof summarySchema>[number] & DashboardFinancialSummaryRow

const journalKindLabels: Record<SettlementJournal['items'][number]['kind'], string> = {
  customer_credit: 'Kundengutschrift',
  customer_refund: 'Kundenerstattung',
  lecturer_repayment: 'Honorarrückzahlung',
  expense_reimbursement: 'Auslagenerstattung',
}

function journalItemKey(item: SettlementJournal['items'][number]) {
  return `${item.kind}:${item.id}:${item.reverses_id ?? 'orig'}`
}

export function useFinanceJournalAndSummary(opts: {
  todayIso: string
  mode: Ref<FinanceMode>
  permissions: ComputedRef<readonly string[]>
  canViewSettlementJournal: ComputedRef<boolean>
}) {
  const portal = usePortal()
  const { session } = usePortalAuth()

  const summaryOpen = ref(false)
  const summaryLoaded = ref(false)
  const summaryLoading = ref(false)
  const summaryError = ref<FinanceError>()
  const summaryRows = shallowRef<SummaryRow[]>([])
  const visibleSummaryRows = computed(() =>
    summaryRows.value.filter((row) =>
      opts.mode.value === 'personal' ? row.kind === 'lecturer' : row.kind !== 'lecturer',
    ),
  )
  let summaryController: AbortController | undefined

  const journalFrom = ref(opts.todayIso.slice(0, 8) + '01')
  const journalTo = ref(opts.todayIso)
  const journalSearch = ref('')
  const journalReport = shallowRef<SettlementJournal>()
  const journalLoading = ref(false)
  const journalError = ref<FinanceError>()
  let journalController: AbortController | undefined

  const journalPeriodValid = computed(
    () =>
      settlementJournalPeriodSchema.safeParse({ p_from: journalFrom.value, p_to: journalTo.value }).success,
  )

  async function loadJournal(force = false) {
    if (!portal || !session.value || !opts.canViewSettlementJournal.value) {
      journalError.value = 'denied'
      return
    }
    const parsed = settlementJournalPeriodSchema.safeParse({
      p_from: journalFrom.value,
      p_to: journalTo.value,
    })
    if (!parsed.success) return
    journalController?.abort()
    const controller = new AbortController()
    journalController = controller
    journalLoading.value = true
    journalError.value = undefined
    const userId = session.value.user.id
    const activeSession = session.value
    const activePerms = opts.permissions.value
    try {
      const loader = () => {
        const ctx = {
          client: portal,
          session: activeSession,
          permissions: activePerms,
          signal: controller.signal,
        }
        const rpc: ScopedRpc = (method, ...args) => scopedRpc(ctx, method, ...args)
        return readJournal(rpc, parsed.data)
      }
      const cacheKey = portalDomainKey(userId, `finance:journal:${parsed.data.p_from}:${parsed.data.p_to}`)
      if (force) invalidateDomainQueries('finance:journal:')
      const report = force
        ? await loader()
        : await swrPortalQuery(
            cacheKey,
            60_000,
            loader,
            (fresh) => {
              if (!controller.signal.aborted) journalReport.value = fresh
            },
            controller.signal,
          )
      if (controller.signal.aborted) return
      journalReport.value = report
    } catch (error) {
      if (!controller.signal.aborted) journalError.value = financeError(error)
    } finally {
      if (!controller.signal.aborted) journalLoading.value = false
    }
  }

  function exportJournal(
    filter: SettlementJournalFilter,
    file: SettlementJournalFile,
    itemKeys: string[] = [],
    searchQuery = '',
  ) {
    if (!journalReport.value) return
    let scoped = filterSettlementJournal(journalReport.value, filter)
    const trimmedSearch = searchQuery.trim().toLocaleLowerCase('de')
    const keySet = new Set(itemKeys)
    if (keySet.size > 0 || trimmedSearch) {
      const items = scoped.items.filter((item) => {
        if (keySet.size > 0) return keySet.has(journalItemKey(item))
        const haystack = [
          journalKindLabels[item.kind],
          item.reference,
          item.currency,
          item.amount,
          item.effective_on,
          item.id,
          item.reverses_id ? 'storniert' : 'erfasst',
        ]
          .join(' ')
          .toLocaleLowerCase('de')
        return haystack.includes(trimmedSearch)
      })
      const grouped = new Map<
        string,
        {
          kind: SettlementJournal['items'][number]['kind']
          currency: SettlementJournal['items'][number]['currency']
          recorded: bigint
          reversed: bigint
        }
      >()
      for (const item of items) {
        const bucketKey = `${item.kind}:${item.currency}`
        const entry = grouped.get(bucketKey) ?? {
          kind: item.kind,
          currency: item.currency,
          recorded: 0n,
          reversed: 0n,
        }
        const cents = accountingCents(item.amount)
        if (item.reverses_id) entry.reversed += cents
        else entry.recorded += cents
        grouped.set(bucketKey, entry)
      }
      const totals = [...grouped.values()].map((entry) => {
        const net = entry.recorded - entry.reversed
        return {
          kind: entry.kind,
          currency: entry.currency,
          recorded: accountingAmount(entry.recorded),
          reversed: accountingAmount(entry.reversed),
          net: net < 0n ? `-${accountingAmount(-net)}` : accountingAmount(net),
        }
      })
      scoped = { ...scoped, items, totals }
    }
    const { name, blob } = journalDownload(scoped, { kind: '', currency: '', posting: '' }, file)
    saveBlob(blob, name)
  }

  async function loadSummary() {
    if (!portal || !session.value) {
      summaryError.value = 'denied'
      return
    }
    summaryController?.abort()
    const controller = new AbortController()
    summaryController = controller
    summaryLoading.value = true
    summaryError.value = undefined
    const activeSession = session.value
    try {
      const cacheKey = portalDomainKey(activeSession.user.id, 'finance:dashboard_financial_summary')
      const parsed = await swrPortalQuery(
        cacheKey,
        60_000,
        async () => {
          const data = await sessionRequest(
            portal,
            activeSession,
            'dashboard_financial_summary',
            {},
            controller.signal,
          )
          return summarySchema.parse(data)
        },
        (fresh) => {
          if (!controller.signal.aborted) {
            summaryRows.value = fresh
            summaryLoaded.value = true
          }
        },
        controller.signal,
      )
      if (controller.signal.aborted) return
      summaryRows.value = parsed
      summaryLoaded.value = true
    } catch (error) {
      if (!controller.signal.aborted) summaryError.value = financeError(error)
    } finally {
      if (!controller.signal.aborted) summaryLoading.value = false
    }
  }

  function onSummaryToggle(open: boolean) {
    summaryOpen.value = open
    if (open && !summaryLoaded.value && !summaryLoading.value) void loadSummary()
  }

  function resetSummary() {
    summaryController?.abort()
    summaryLoaded.value = false
    summaryRows.value = []
    summaryError.value = undefined
    if (summaryOpen.value) void loadSummary()
  }

  function resetJournal() {
    journalController?.abort()
    journalReport.value = undefined
    journalError.value = undefined
    journalSearch.value = ''
  }

  onScopeDispose(() => {
    summaryController?.abort()
    journalController?.abort()
  })

  return {
    summaryOpen,
    summaryLoaded,
    summaryLoading,
    summaryError,
    visibleSummaryRows,
    loadSummary,
    onSummaryToggle,
    resetSummary,
    journalFrom,
    journalTo,
    journalSearch,
    journalReport,
    journalLoading,
    journalError,
    journalPeriodValid,
    loadJournal,
    exportJournal,
    resetJournal,
  }
}
