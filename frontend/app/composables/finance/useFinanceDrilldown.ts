import { computed, ref, watch, type Ref } from 'vue'
import type { ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import { financeStatuses, type FinanceInvoice, type FinanceMode } from '~/lib/finance'
import { downloadDatevCsv } from '~/lib/finance-csv'

export function useFinanceDrilldown(opts: {
  todayIso: string
  mode: Ref<FinanceMode>
  invoices: Ref<FinanceInvoice[]>
  fields: { status: string; currency: string }
  loadHistory: (append?: boolean) => Promise<void>
}) {
  const drilldownMonth = ref('')
  const openSliceOnly = ref(false)

  const displayedInvoices = computed(() =>
    opts.invoices.value.filter((inv) => {
      if (drilldownMonth.value && !inv.issued_on.startsWith(drilldownMonth.value)) return false
      if (openSliceOnly.value && inv.status !== 'submitted' && inv.status !== 'approved') return false
      return true
    }),
  )

  watch(
    () => opts.fields.status,
    (next) => {
      if (next) openSliceOnly.value = false
    },
  )

  const drilldownChips = computed<ActiveFilterChip[]>(() => {
    const chips: ActiveFilterChip[] = []
    if (drilldownMonth.value) chips.push({ key: 'month', label: `Fokus: ${drilldownMonth.value}` })
    if (openSliceOnly.value) {
      chips.push({ key: 'status', label: 'Status: Offen (eingereicht & freigegeben)' })
    } else if (opts.fields.status) {
      const label =
        opts.fields.status in financeStatuses
          ? financeStatuses[opts.fields.status as keyof typeof financeStatuses]
          : opts.fields.status
      chips.push({ key: 'status', label: `Status: ${label}` })
    }
    if (opts.fields.currency) chips.push({ key: 'currency', label: `Währung: ${opts.fields.currency}` })
    return chips
  })

  function onOverviewSelectMonth(month: string, currency: FinanceInvoice['currency']) {
    drilldownMonth.value = month
    opts.fields.currency = currency
    void opts.loadHistory()
  }

  function onOverviewSelectStatus(status: '' | 'paid' | 'approved', currency: FinanceInvoice['currency']) {
    if (status === 'approved') {
      openSliceOnly.value = true
      opts.fields.status = ''
    } else {
      openSliceOnly.value = false
      opts.fields.status = status
    }
    opts.fields.currency = currency
    void opts.loadHistory()
  }

  function removeDrilldownChip(key: string) {
    if (key === 'month') drilldownMonth.value = ''
    if (key === 'status') {
      openSliceOnly.value = false
      opts.fields.status = ''
    }
    if (key === 'currency') opts.fields.currency = ''
    void opts.loadHistory()
  }

  function resetDrilldown() {
    drilldownMonth.value = ''
    openSliceOnly.value = false
    opts.fields.status = ''
    opts.fields.currency = ''
    void opts.loadHistory()
  }

  function resetDrilldownFlags() {
    drilldownMonth.value = ''
    openSliceOnly.value = false
  }

  function exportInvoicesDatev() {
    if (!displayedInvoices.value.length) return
    let periodStart: string | undefined
    let periodEnd: string | undefined
    if (/^\d{4}-\d{2}$/.test(drilldownMonth.value)) {
      const [yearStr, monthStr] = drilldownMonth.value.split('-')
      const lastDay = new Date(Date.UTC(Number(yearStr), Number(monthStr), 0)).getUTCDate()
      periodStart = `${drilldownMonth.value}-01`
      periodEnd = `${drilldownMonth.value}-${String(lastDay).padStart(2, '0')}`
    }
    downloadDatevCsv(
      `luminovia-rechnungen-datev-${opts.todayIso}.csv`,
      displayedInvoices.value.map((inv) => ({
        amount: inv.total_amount.toFixed(2),
        // Personal (lecturer outgoing invoice): Soll 10000 (Debitor) / Haben 8400 (Erlöse 19% USt).
        // Staff (incoming lecturer invoice): Soll 3100 (Fremdleistungen) / Haben 70000 (Kreditor).
        // Cancelled invoices flip S -> H as reversal entries.
        debitCredit: inv.status === 'cancelled' ? 'H' : 'S',
        currency: inv.currency,
        documentDate: inv.issued_on,
        reference: inv.number,
        bookingText: `${inv.number} ${inv.user_name}`.trim(),
        account: opts.mode.value === 'personal' ? '10000' : '3100',
        contraAccount: opts.mode.value === 'personal' ? '8400' : '70000',
      })),
      { periodStart, periodEnd, description: 'Luminovia Rechnungen' },
    )
  }

  return {
    drilldownMonth,
    openSliceOnly,
    displayedInvoices,
    drilldownChips,
    onOverviewSelectMonth,
    onOverviewSelectStatus,
    removeDrilldownChip,
    resetDrilldown,
    resetDrilldownFlags,
    exportInvoicesDatev,
  }
}
