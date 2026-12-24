<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { DateTime } from 'luxon'
import { computed, defineAsyncComponent, reactive, ref, shallowRef, watch } from 'vue'
import { Plus, Wallet } from 'lucide-vue-next'
import ExportButton from '~/components/atoms/ExportButton.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Dialog from '~/components/ui/Dialog.vue'
const FinanceExpenseEditor = defineAsyncComponent(
  () => import('~/components/organisms/FinanceExpenseEditor.vue'),
)
import FinanceExpenseFilterBar from '~/components/organisms/FinanceExpenseFilterBar.vue'
import FinanceExpenseList, { type BulkExpenseAction } from '~/components/organisms/FinanceExpenseList.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { downloadExpenseReceipt, saveBlob } from '~/lib/document-download'
import { uploadDocument } from '~/lib/document-upload'
import { invoiceDate, type FinanceMode } from '~/lib/finance'
import { financeGuard } from '~/lib/finance-actions'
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
const props = defineProps<{ mode: FinanceMode }>()
const config = useRuntimeConfig().public
const visible = ref(false)
const limit = ref(25)
const editor = ref<ExpenseEditor>()
const saved = ref('')
const actionError = ref('')

const period = (unit: 'month' | 'last_month' | 'quarter' | 'year') => {
  const now = DateTime.local()
  if (unit === 'last_month') {
    const prev = now.minus({ months: 1 })
    return { p_from: prev.startOf('month').toISODate()!, p_through: prev.endOf('month').toISODate()! }
  }
  return { p_from: now.startOf(unit).toISODate()!, p_through: now.endOf(unit).toISODate()! }
}
const form = reactive<ExpenseFilters>({ ...period('year'), ...filters() })
const applied = shallowRef({ ...form })
const selectedExportRows = shallowRef<Expense[]>([])
const { run, state, error, busy, data, retry } = useScopedAction(
  () => (visible.value ? JSON.stringify([props.mode, applied.value]) : undefined),
  async (rpc, ctx) => {
    const mode = props.mode
    const actor = ctx.session.user.id
    const f = applied.value
    await financeGuard(ctx, mode, mode === 'personal')
    return { ctx, actor, mode, f, report: await expenses(rpc, mode, actor, f) }
  },
)

watch(visible, (open) => emit('expanded', open), { immediate: true })
watch([editor, busy], () => emit('editing', !!editor.value || busy.value))
const dimensions = shallowRef<Expense[]>([])
watch(
  data,
  (current, previous) => {
    editor.value = undefined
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
const filtersMatchApplied = computed(() => JSON.stringify(form) === JSON.stringify(applied.value))
const exportTargets = computed(() =>
  selectedExportRows.value.length ? selectedExportRows.value : (data.value?.report.items ?? []),
)

function apply() {
  if (!valid.value || busy.value) return
  saved.value = ''
  actionError.value = ''
  if (JSON.stringify(applied.value) === JSON.stringify(form)) retry.value++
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
function exportJson() {
  if (!data.value || !filtersMatchApplied.value) return
  const targets = exportTargets.value
  if (!targets.length) return
  saveBlob(
    new Blob([JSON.stringify(targets, null, 2)], { type: 'application/json;charset=utf-8' }),
    'lecturer-expenses.json',
  )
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
      retry.value++
    },
  )
}
function bulkAction(payload: BulkExpenseAction) {
  if (props.mode !== 'staff' || !payload.rows.length || busy.value) return
  saved.value = ''
  actionError.value = ''
  void run(
    async (rpc, { ctx, actor, mode }, key) => {
      await financeGuard(ctx, mode, false)
      let succeeded = 0
      const failed: string[] = []
      for (const row of payload.rows) {
        if (ctx.signal.aborted) break
        const actions = expenseActions(mode, actor, row)
        if (!actions.includes(payload.action)) {
          failed.push(row.title)
          continue
        }
        const editorState: ExpenseEditor = {
          row,
          actions,
          options: [],
          invoices: [],
          draft: {
            action: payload.action,
            claim: row.claim_id,
            session: row.session_id ?? '',
            category: row.category,
            spent: row.spent_on,
            currency: row.currency,
            description: row.description,
            amount: payload.action === 'approve' ? row.requested_amount : '',
            receipt: row.receipt_version_id ?? '',
            name: row.receipt_name ?? '',
            note: payload.action === 'reimburse' ? '' : payload.note,
            invoice: '',
            paid: payload.action === 'reimburse' ? payload.paidOn : '',
            reference: payload.action === 'reimburse' ? payload.reference : '',
          },
        }
        try {
          await saveExpense(rpc, editorState, key)
          succeeded++
        } catch {
          failed.push(row.title)
        }
      }
      return { succeeded, failed }
    },
    ({ succeeded, failed }) => {
      const label =
        payload.action === 'approve'
          ? 'freigegeben'
          : payload.action === 'rejected'
            ? 'abgelehnt'
            : 'als erstattet markiert'
      if (succeeded > 0) saved.value = `${succeeded} Auslage(n) ${label}.`
      if (failed.length) actionError.value = `Nicht aktualisiert: ${failed.join(', ')}.`
      retry.value++
    },
  )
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
  <section class="space-y-3" :class="{ 'w-full': visible }">
    <Button
      variant="tinted"
      shape="pill"
      :aria-expanded="visible"
      :disabled="busy"
      @click="visible = !visible"
      ><Wallet aria-hidden="true" />Auslagen</Button
    >
    <Card v-if="visible" accent="peach" class="space-y-3 rounded-2xl p-4">
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="me-auto font-display text-lg font-semibold tracking-tight">
          {{ mode === 'staff' ? 'Auslagen prüfen' : 'Meine Auslagen' }}
        </h2>
        <Button v-if="data && mode === 'personal'" shape="pill" :disabled="busy" @click="edit()"
          ><Plus aria-hidden="true" />Auslage einreichen</Button
        >
        <ExportButton
          v-if="data"
          format="csv"
          class="rounded-full"
          :disabled="busy || !filtersMatchApplied || !exportTargets.length"
          @click="exportCsv"
          >{{
            selectedExportRows.length ? `CSV (${selectedExportRows.length})` : 'Auslagen als CSV'
          }}</ExportButton
        >
        <ExportButton
          v-if="data"
          format="json"
          class="rounded-full"
          :disabled="busy || !filtersMatchApplied || !exportTargets.length"
          @click="exportJson"
          >{{
            selectedExportRows.length ? `JSON (${selectedExportRows.length})` : 'Auslagen als JSON'
          }}</ExportButton
        >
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
      <Alert v-if="saved" tone="success">{{ saved }}</Alert>
      <Alert v-if="(actionError || error) && !editor" tone="destructive">{{ actionError || error }}</Alert>
      <AsyncState v-if="!data" :state="state" @retry="retry++" />
      <FinanceExpenseList
        v-else
        :mode="mode"
        :actor="data.actor"
        :totals="data.report.totals"
        :items="data.report.items"
        :limit="limit"
        :busy="busy"
        @download="download"
        @edit="edit"
        @more="limit += 25"
        @bulk-action="bulkAction"
        @selection-change="selectedExportRows = $event"
      />
      <Dialog
        v-if="editor"
        open
        :title="mode === 'staff' ? 'Auslage bearbeiten' : 'Auslage einreichen'"
        class="max-h-[min(92dvh,56rem)] w-[min(52rem,calc(100%-2rem))]"
        @update:open="!$event && close()"
      >
        <FinanceExpenseEditor
          v-model="editor"
          :busy="busy"
          :error="error"
          @download="editor.row && download(editor.row)"
          @upload="upload"
          @save="save"
        />
      </Dialog>
    </Card>
  </section>
</template>
