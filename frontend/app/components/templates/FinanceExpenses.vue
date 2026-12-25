<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { useToast } from '#imports'
import {
  endOfMonth,
  endOfQuarter,
  endOfYear,
  format,
  startOfMonth,
  startOfQuarter,
  startOfYear,
  subMonths,
} from 'date-fns'
import { computed, defineAsyncComponent, reactive, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
const FinanceExpenseEditor = defineAsyncComponent(
  () => import('~/components/organisms/FinanceExpenseEditor.vue'),
)
import FinanceExpenseFilterBar from '~/components/organisms/FinanceExpenseFilterBar.vue'
import FinanceExpenseList, { type BulkExpenseAction } from '~/components/organisms/FinanceExpenseList.vue'
import { portalCardClass } from '~/lib/tones'
import { useScopedAction } from '~/composables/useScopedAction'
import { downloadExpenseReceipt, saveBlob } from '~/lib/document-download'
import { uploadDocument } from '~/lib/document-upload'
import { invoiceDate, type FinanceMode } from '~/lib/finance'
import { financeGuard, runBounded } from '~/lib/finance-actions'
import { downloadDatevCsv } from '~/lib/finance-csv'
import { invalidateDomainQueries, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import {
  expenseActions,
  expenseCsv,
  expenseEditor,
  expenseQuery,
  expenses,
  filters,
  saveExpense,
  type Expense,
  type ExpenseEditor,
  type ExpenseFilters,
} from '~/lib/finance-expenses'

const emit = defineEmits<{ editing: [value: boolean]; expanded: [value: boolean] }>()
const props = withDefaults(defineProps<{ mode: FinanceMode; embedded?: boolean }>(), { embedded: false })
const toast = useToast()
const config = useRuntimeConfig().public
const visible = ref(props.embedded)
const isOpen = computed(() => props.embedded || visible.value)
const limit = ref(25)
const sortBy = ref<'date_desc' | 'date_asc' | 'amount_desc' | 'title_asc'>('date_desc')
const sortItems: { label: string; value: 'date_desc' | 'date_asc' | 'amount_desc' | 'title_asc' }[] = [
  { label: 'Neueste zuerst', value: 'date_desc' },
  { label: 'Älteste zuerst', value: 'date_asc' },
  { label: 'Höchster Betrag', value: 'amount_desc' },
  { label: 'Titel A–Z', value: 'title_asc' },
]
const correctionOpen = ref(false)
const correctionNote = ref('')
const editor = ref<ExpenseEditor>()
const saved = ref('')
const actionError = ref('')

const period = (unit: 'month' | 'last_month' | 'quarter' | 'year') => {
  const today = new Date()
  const now = new Date(today.getFullYear(), today.getMonth(), today.getDate(), 12)
  if (unit === 'last_month') {
    const prev = subMonths(startOfMonth(now), 1)
    return { p_from: format(prev, 'yyyy-MM-dd'), p_through: format(endOfMonth(prev), 'yyyy-MM-dd') }
  }
  if (unit === 'month') {
    return {
      p_from: format(startOfMonth(now), 'yyyy-MM-dd'),
      p_through: format(endOfMonth(now), 'yyyy-MM-dd'),
    }
  }
  if (unit === 'quarter') {
    return {
      p_from: format(startOfQuarter(now), 'yyyy-MM-dd'),
      p_through: format(endOfQuarter(now), 'yyyy-MM-dd'),
    }
  }
  return {
    p_from: format(startOfYear(now), 'yyyy-MM-dd'),
    p_through: format(endOfYear(now), 'yyyy-MM-dd'),
  }
}
function parseDecimalToCents(value: string): bigint {
  const cleaned = value.trim().replace(',', '.')
  const match = /^([+-]?)(\d+)(?:\.(\d+))?$/.exec(cleaned)
  if (!match) return 0n
  const sign = match[1] === '-' ? -1n : 1n
  const whole = BigInt(match[2]!)
  const frac = BigInt((match[3] ?? '').padEnd(2, '0').slice(0, 2))
  return sign * (whole * 100n + frac)
}
function expenseFilterKey(f: ExpenseFilters): string {
  return JSON.stringify([
    f.p_from,
    f.p_through,
    f.p_state,
    f.p_currency,
    f.p_assignment,
    f.p_lecturer,
    f.p_customer,
    f.p_course,
  ])
}
const form = reactive<ExpenseFilters>({ ...period('year'), ...filters() })
const applied = shallowRef({ ...form })
const selectedExportRows = shallowRef<Expense[]>([])
const { run, state, error, busy, data, retry } = useScopedAction(
  () => (isOpen.value ? JSON.stringify([props.mode, expenseFilterKey(applied.value)]) : undefined),
  async (rpc, ctx) => {
    const mode = props.mode
    const actor = ctx.session.user.id
    const f = applied.value
    const fKey = expenseFilterKey(f)
    const cacheKey = portalDomainKey(actor, `finance:expenses:${mode}:${fKey}`)
    const report = await swrPortalQuery(
      cacheKey,
      30_000,
      async () => {
        await financeGuard(ctx, mode, mode === 'personal')
        return expenses(rpc, mode, actor, f)
      },
      (fresh) => {
        if (
          data.value &&
          data.value.actor === actor &&
          data.value.mode === mode &&
          expenseFilterKey(data.value.f) === fKey
        ) {
          data.value = { ...data.value, report: fresh, fromSwr: true }
        }
      },
      ctx.signal,
    )
    return { ctx, actor, mode, f, report, fromSwr: false }
  },
)

watch(isOpen, (open) => emit('expanded', open), { immediate: true })
watch([editor, busy], () => emit('editing', !!editor.value || busy.value))
const dimensions = shallowRef<Expense[]>([])
watch(
  data,
  (current, previous) => {
    if (current?.fromSwr) {
      dimensions.value = current.report.items
      const validIds = new Set(current.report.items.map((row) => row.id))
      const pruned = selectedExportRows.value.filter((row) => validIds.has(row.id))
      if (pruned.length !== selectedExportRows.value.length) selectedExportRows.value = pruned
      return
    }
    editor.value = undefined
    correctionOpen.value = false
    limit.value = 25
    selectedExportRows.value = []
    if (!current) {
      if (previous?.ctx.session.user.id) dimensions.value = []
      return
    }
    dimensions.value = current.report.items
  },
  { flush: 'sync' },
)

const groups = computed(() => {
  const pairs = (id: keyof Expense, name: keyof Expense, fallback: string) => [
    ...new Map(
      dimensions.value.flatMap((row) =>
        row[id] ? [[String(row[id]), String(row[name] || fallback)] as const] : [],
      ),
    ),
  ]
  const courseEntries = new Map<string, { title: string; date: string }>()
  for (const row of dimensions.value) {
    if (!row.course_id || courseEntries.has(row.course_id)) continue
    const date = (row.session_starts_at ?? row.spent_on ?? '').slice(0, 10)
    courseEntries.set(row.course_id, {
      title: row.title?.trim() || '',
      date: date ? invoiceDate(date) : '',
    })
  }
  const titleCounts = new Map<string, number>()
  for (const entry of courseEntries.values()) {
    if (entry.title) titleCounts.set(entry.title, (titleCounts.get(entry.title) ?? 0) + 1)
  }
  let unnamed = 0
  const courseValues = [...courseEntries.entries()].map(([id, entry]) => {
    let label = entry.title
    if (!label) {
      unnamed++
      label = entry.date ? `Kurs · ${entry.date}` : `Kurs ${unnamed}`
    } else if ((titleCounts.get(label) ?? 0) > 1 && entry.date) {
      label = `${label} · ${entry.date}`
    }
    return [id, label] as const
  })
  return [
    { id: 'p_assignment', name: 'Auftrag', values: pairs('claim_id', 'title', 'Auftrag') },
    ...(props.mode === 'staff'
      ? ([
          {
            id: 'p_customer',
            name: 'Kunde',
            values: pairs('customer_id', 'customer_name', 'Unbekannter Kunde'),
          },
          {
            id: 'p_lecturer',
            name: 'Lehrkraft',
            values: pairs('lecturer_id', 'lecturer_name', 'Unbekannte Lehrkraft'),
          },
          { id: 'p_course', name: 'Kurs', values: courseValues },
        ] as const)
      : []),
  ] as const
})

const valid = computed(() => {
  try {
    expenseQuery(props.mode, form)
    return true
  } catch {
    return false
  }
})
const filtersMatchApplied = computed(() => expenseFilterKey(form) === expenseFilterKey(applied.value))
const exportTargets = computed(() =>
  selectedExportRows.value.length ? selectedExportRows.value : (data.value?.report.items ?? []),
)
const exportLabel = computed(() =>
  selectedExportRows.value.length ? `Exportieren (${selectedExportRows.value.length})` : 'Exportieren',
)
const sortedItems = computed(() => {
  const list = data.value?.report.items ?? []
  return [...list].sort((a, b) => {
    if (sortBy.value === 'date_asc') return a.spent_on.localeCompare(b.spent_on)
    if (sortBy.value === 'amount_desc') {
      const diff = parseDecimalToCents(b.requested_amount) - parseDecimalToCents(a.requested_amount)
      return diff > 0n ? 1 : diff < 0n ? -1 : 0
    }
    if (sortBy.value === 'title_asc') return a.title.localeCompare(b.title, 'de')
    return b.spent_on.localeCompare(a.spent_on)
  })
})
const correctionTargets = computed(() => {
  const actor = data.value?.actor ?? ''
  if (props.mode !== 'staff' || !actor) return []
  return selectedExportRows.value.filter((row) => expenseActions('staff', actor, row).includes('correction'))
})

function apply() {
  if (!valid.value || busy.value) return
  saved.value = ''
  actionError.value = ''
  invalidateDomainQueries('finance:expenses:')
  if (expenseFilterKey(applied.value) === expenseFilterKey(form)) retry.value++
  else applied.value = { ...form }
}
function reset(unit: 'month' | 'last_month' | 'quarter' | 'year' = 'year') {
  Object.assign(form, period(unit), filters())
  apply()
}
function edit(row?: Expense) {
  saved.value = ''
  actionError.value = ''
  void run(
    (rpc, { actor, mode }) => expenseEditor(rpc, mode, actor, row),
    (value) => (editor.value = value),
  )
}
function upload(file: File) {
  const d = editor.value?.draft
  if (!d || props.mode !== 'personal' || busy.value) return
  d.receipt = d.name = ''
  if (!file.size || file.size > 10 * 1024 * 1024) {
    error.value = 'Bitte eine nicht leere Datei bis 10 MiB wählen.'
    return
  }
  void run(
    async (_, { ctx }, key) => {
      await financeGuard(ctx, 'personal', true)
      const identity = [
        file.name,
        file.size,
        file.lastModified,
        Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', await file.arrayBuffer()))),
      ]
      return uploadDocument(
        ctx.client,
        ctx.session,
        config,
        { scope: 'expense-receipt', kind: 'expense_receipt' },
        file,
        key(identity),
        ctx.signal,
      )
    },
    (doc) => {
      d.receipt = doc.current_version_id
      d.name = file.name
    },
  )
}
function download(row: Expense) {
  void run(
    (_, { ctx }) =>
      downloadExpenseReceipt({
        ...ctx,
        config,
        expenseId: row.id,
        versionId: row.receipt_version_id,
        name: row.receipt_name,
      }),
    () => {},
  )
}
function exportCsv() {
  if (!data.value) return
  if (filtersMatchApplied.value) {
    const targets = exportTargets.value
    if (!targets.length) return
    saveBlob(new Blob([expenseCsv(targets)], { type: 'text/csv;charset=utf-8' }), 'lecturer-expenses.csv')
    return
  }
  void run(
    async (rpc, { ctx, mode, actor, f }) => {
      await financeGuard(ctx, mode, mode === 'personal')
      return expenseCsv((await expenses(rpc, mode, actor, f)).items)
    },
    (text) => saveBlob(new Blob([text], { type: 'text/csv;charset=utf-8' }), 'lecturer-expenses.csv'),
  )
}
function expenseDatevAccount(category: Expense['category']): string {
  // SKR03 expense accounts against creditor 70000 (Soll expense / Haben 70000).
  switch (category) {
    case 'travel':
    case 'parking':
      return '4660'
    case 'meals':
      return '4664'
    case 'accommodation':
      return '4666'
    case 'materials':
      return '4980'
    case 'other':
      return '4900'
  }
}

function exportDatev() {
  if (!data.value || !filtersMatchApplied.value) return
  const targets = exportTargets.value
  if (!targets.length) return
  downloadDatevCsv(
    'lecturer-expenses-datev.csv',
    targets.map((row) => ({
      amount: row.approved_amount ?? row.requested_amount,
      debitCredit: 'S',
      currency: row.currency,
      documentDate: row.spent_on,
      reference: row.invoice_number ?? row.payment_reference ?? row.id.slice(0, 8),
      bookingText: `${row.title} ${row.lecturer_name}`.trim(),
      account: expenseDatevAccount(row.category),
      contraAccount: '70000',
    })),
    { periodStart: applied.value.p_from, periodEnd: applied.value.p_through, description: 'Auslagen' },
  )
}
function exportJson() {
  if (!data.value || !filtersMatchApplied.value) return
  const targets = exportTargets.value
  if (!targets.length) return
  saveBlob(
    new Blob([JSON.stringify(targets, null, 2)], { type: 'application/json;charset=utf-8' }),
    'lecturer-expenses.json',
  )
}
function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv') exportCsv()
  else if (format === 'datev') exportDatev()
  else if (format === 'json') exportJson()
}
function save() {
  const value = editor.value
  if (!value) return
  actionError.value = ''
  void run(
    async (rpc, { ctx, actor, mode }, key) => {
      if (!expenseActions(mode, actor, value.row).includes(value.draft.action)) throw new Error('denied')
      await financeGuard(ctx, mode, mode === 'personal')
      return saveExpense(rpc, value, key)
    },
    () => {
      saved.value = 'Auslage gespeichert.'
      toast.add({ title: 'Auslage gespeichert', color: 'success' })
      retry.value++
    },
    { invalidate: ['finance:expenses:', 'finance:'] },
  )
}
function runBulkExpense(
  action: 'approve' | 'rejected' | 'reimburse' | 'correction',
  rows: Expense[],
  note: string,
  paidOn = '',
  reference = '',
) {
  if (props.mode !== 'staff' || !rows.length || busy.value) return
  saved.value = ''
  actionError.value = ''
  void run(
    async (rpc, { ctx, actor, mode }, key) => {
      await financeGuard(ctx, mode, false)
      let succeeded = 0
      const failed: string[] = []
      await runBounded(
        rows,
        4,
        async (row) => {
          const actions = expenseActions(mode, actor, row)
          if (!actions.includes(action)) {
            failed.push(row.title)
            return
          }
          const editorState: ExpenseEditor = {
            row,
            actions,
            options: [],
            invoices: [],
            draft: {
              action,
              claim: row.claim_id,
              session: row.session_id ?? '',
              category: row.category,
              spent: row.spent_on,
              currency: row.currency,
              description: row.description,
              amount: action === 'approve' ? row.requested_amount : '',
              receipt: row.receipt_version_id ?? '',
              name: row.receipt_name ?? '',
              note: action === 'reimburse' ? '' : note,
              invoice: '',
              paid: action === 'reimburse' ? paidOn : '',
              reference: action === 'reimburse' ? reference : '',
            },
          }
          try {
            await saveExpense(rpc, editorState, key)
            succeeded++
          } catch {
            failed.push(row.title)
          }
        },
        ctx.signal,
      )
      return { succeeded, failed }
    },
    ({ succeeded, failed }) => {
      const label =
        action === 'approve'
          ? 'freigegeben'
          : action === 'rejected'
            ? 'abgelehnt'
            : action === 'correction'
              ? 'zur Korrektur angefordert'
              : 'als erstattet markiert'
      if (succeeded > 0) {
        const message = `${succeeded} Auslage(n) ${label}.`
        saved.value = message
        toast.add({
          title: 'Auslagen aktualisiert',
          description: message,
          color: failed.length ? 'warning' : 'success',
        })
      }
      if (failed.length) {
        const message = `Nicht aktualisiert: ${failed.join(', ')}.`
        actionError.value = message
        if (!succeeded) {
          toast.add({ title: 'Aktualisierung fehlgeschlagen', description: message, color: 'error' })
        }
      }
      retry.value++
    },
    { invalidate: ['finance:expenses:', 'finance:'] },
  )
}
function bulkAction(payload: BulkExpenseAction) {
  runBulkExpense(
    payload.action,
    payload.rows,
    payload.action === 'reimburse' ? '' : payload.note,
    payload.action === 'reimburse' ? payload.paidOn : '',
    payload.action === 'reimburse' ? payload.reference : '',
  )
}
function openCorrectionDialog() {
  if (!correctionTargets.value.length || busy.value) return
  correctionNote.value = ''
  correctionOpen.value = true
}
function confirmBulkCorrection() {
  const note = correctionNote.value.trim()
  if (!correctionTargets.value.length || !note || busy.value) return
  correctionOpen.value = false
  runBulkExpense('correction', [...correctionTargets.value], note)
}
function close() {
  if (!busy.value) {
    editor.value = undefined
    error.value = ''
    actionError.value = ''
  }
}
</script>

<template>
  <section class="space-y-3" :class="{ 'w-full': isOpen }">
    <UButton
      v-if="!embedded"
      color="primary"
      variant="soft"
      icon="i-lucide-wallet"
      class="rounded-full ring-1 ring-inset ring-primary/25"
      :aria-expanded="visible"
      :disabled="busy"
      @click="visible = !visible"
    >
      Auslagen
    </UButton>
    <UCard
      v-if="isOpen"
      :class="[portalCardClass({ accent: 'peach' }), 'rounded-2xl']"
      :ui="{ body: 'space-y-3 p-4' }"
    >
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="me-auto font-display text-lg font-semibold tracking-tight">
          {{ mode === 'staff' ? 'Auslagen prüfen' : 'Meine Auslagen' }}
        </h2>
        <USelect
          v-if="data"
          v-model="sortBy"
          :items="sortItems"
          value-key="value"
          label-key="label"
          aria-label="Sortierung"
          class="max-w-44"
          :disabled="busy"
        />
        <UButton
          v-if="data && mode === 'personal'"
          color="primary"
          variant="solid"
          icon="i-lucide-plus"
          class="rounded-full"
          :disabled="busy"
          @click="edit()"
        >
          Auslage einreichen
        </UButton>
        <UButton
          v-if="data && mode === 'staff' && correctionTargets.length"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="openCorrectionDialog"
        >
          Korrektur anfordern ({{ correctionTargets.length }})
        </UButton>
        <FinanceExportMenu
          v-if="data"
          :options="['csv', 'datev', 'json']"
          :label="exportLabel"
          :disabled="busy || !filtersMatchApplied || !exportTargets.length"
          @select="onExportSelect"
        />
      </div>
      <FinanceExpenseFilterBar
        :model-value="form"
        :groups="groups"
        :valid="valid"
        :busy="busy"
        @update:model-value="Object.assign(form, $event)"
        @apply="apply"
        @reset="reset"
      />
      <UAlert v-if="saved" color="success" variant="soft" role="status" :title="saved" />
      <UAlert
        v-if="(actionError || error) && !editor"
        color="error"
        variant="soft"
        role="alert"
        :title="actionError || error"
      />
      <AsyncState v-if="!data" :state="state" variant="rows" :count="4" @retry="retry++" />
      <FinanceExpenseList
        v-else
        :mode="mode"
        :actor="data.actor"
        :totals="data.report.totals"
        :items="sortedItems"
        :limit="limit"
        :busy="busy"
        @download="download"
        @edit="edit"
        @more="limit += 25"
        @bulk-action="bulkAction"
        @selection-change="selectedExportRows = $event"
      />
      <UModal
        :open="!!editor"
        :title="mode === 'staff' ? 'Auslage bearbeiten' : 'Auslage einreichen'"
        description="Beleg, Betrag und Details der Auslage erfassen oder prüfen."
        :dismissible="!busy"
        :ui="{
          content: 'max-h-[min(92dvh,56rem)] w-[min(52rem,calc(100%-2rem))] max-w-none',
          body: 'min-h-0 flex-1 overflow-y-auto',
        }"
        @update:open="!$event && close()"
      >
        <template #body>
          <FinanceExpenseEditor
            v-if="editor"
            v-model="editor"
            :busy="busy"
            :error="error"
            @download="editor.row && download(editor.row)"
            @upload="upload"
            @save="save"
          />
        </template>
      </UModal>
      <UModal
        :open="correctionOpen"
        title="Korrektur anfordern"
        :description="`${correctionTargets.length} ausgewählte Auslage(n)`"
        :dismissible="!busy"
        @update:open="!busy && (correctionOpen = $event)"
      >
        <template #body>
          <div class="grid gap-3 text-sm">
            <label class="grid gap-1 font-medium">
              Hinweis zur Korrektur (erforderlich)
              <UTextarea v-model="correctionNote" maxlength="1000" required :disabled="busy" />
            </label>
          </div>
        </template>
        <template #footer>
          <div class="flex flex-wrap justify-end gap-2">
            <UButton
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="correctionOpen = false"
            >
              Abbrechen
            </UButton>
            <UButton
              color="primary"
              variant="solid"
              class="rounded-full"
              :disabled="busy || !correctionNote.trim() || !correctionTargets.length"
              @click="confirmBulkCorrection"
            >
              Korrektur anfordern
            </UButton>
          </div>
        </template>
      </UModal>
    </UCard>
  </section>
</template>
