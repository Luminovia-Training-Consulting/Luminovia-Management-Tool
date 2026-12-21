<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, reactive, ref, watch } from 'vue'
import { DateTime } from 'luxon'
import { useScopedAction } from '~/composables/useScopedAction'
import {
  expenseActions,
  expenseCsv,
  expenseEditor,
  expenseNames,
  expenseQuery,
  expenseStates,
  expenses,
  filters,
  saveExpense,
  type Expense,
  type ExpenseEditor,
  type ExpenseFilters,
} from '~/lib/finance-expenses'
import { financeCurrencies, invoiceDate, money, type FinanceMode } from '~/lib/finance'
import { financeGuard } from '~/lib/finance-actions'
import { downloadExpenseReceipt, saveBlob } from '~/lib/document-download'
import { uploadDocument } from '~/lib/document-upload'
import FinanceExpenseEditor from '~/components/organisms/FinanceExpenseEditor.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
const emit = defineEmits<{ editing: [value: boolean] }>()
const props = defineProps<{ mode: FinanceMode }>()
const config = useRuntimeConfig().public
const visible = ref(false),
  limit = ref(25),
  editor = ref<ExpenseEditor>(),
  saved = ref('')
const period = (unit: 'month' | 'quarter' | 'year') => {
  const now = DateTime.local()
  return { p_from: now.startOf(unit).toISODate()!, p_through: now.endOf(unit).toISODate()! }
}
const form = reactive<ExpenseFilters>({ ...period('year'), ...filters() })
const applied = ref({ ...form })
const { run, state, error, busy, data, retry } = useScopedAction(
  () => (visible.value ? JSON.stringify([props.mode, applied.value]) : undefined),
  async (rpc, ctx) => {
    const mode = props.mode,
      actor = ctx.session.user.id,
      f = applied.value
    await financeGuard(ctx, mode, mode === 'personal')
    return { ctx, actor, mode, f, report: await expenses(rpc, mode, actor, f) }
  },
)
watch([editor, busy], () => emit('editing', !!editor.value || busy.value))
const dimensions = ref<Expense[]>([])
watch(
  data,
  (current, previous) => {
    editor.value = undefined
    limit.value = 25
    if (!current) {
      if (previous?.ctx.session.user.id) dimensions.value = []
      return
    }
    dimensions.value = current.report.items
  },
  { flush: 'sync' },
)
const groups = computed(() => {
  const pairs = (id: keyof Expense, name: keyof Expense) => [
    ...new Map(
      dimensions.value.flatMap((row) =>
        row[id] ? [[String(row[id]), String(row[name] || row[id])] as const] : [],
      ),
    ),
  ]
  return [
    { id: 'p_assignment', name: 'Auftrag', values: pairs('claim_id', 'title') },
    ...(props.mode === 'staff'
      ? ([
          { id: 'p_customer', name: 'Kunde', values: pairs('customer_id', 'customer_name') },
          { id: 'p_lecturer', name: 'Lehrkraft', values: pairs('lecturer_id', 'lecturer_name') },
          { id: 'p_course', name: 'Kurs', values: pairs('course_id', 'course_id') },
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
function apply() {
  if (!valid.value || busy.value) return
  saved.value = ''
  if (JSON.stringify(applied.value) === JSON.stringify(form)) retry.value++
  else applied.value = { ...form }
}
function reset(unit: 'month' | 'quarter' | 'year' = 'year') {
  Object.assign(form, period(unit), filters())
  apply()
}
function edit(row?: Expense) {
  saved.value = ''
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
  void run(
    async (rpc, { ctx, mode, actor, f }) => {
      await financeGuard(ctx, mode, mode === 'personal')
      return expenseCsv((await expenses(rpc, mode, actor, f)).items)
    },
    (text) => saveBlob(new Blob([text], { type: 'text/csv;charset=utf-8' }), 'lecturer-expenses.csv'),
  )
}
function save() {
  const value = editor.value
  if (!value) return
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
function close() {
  if (!busy.value) {
    editor.value = undefined
    error.value = ''
  }
}
</script>
<template>
  <section class="space-y-3">
    <Button variant="outline" :aria-expanded="visible" :disabled="busy" @click="visible = !visible"
      >Auslagen</Button
    >
    <Card v-if="visible" class="space-y-3 p-4">
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="me-auto font-semibold">{{ mode === 'staff' ? 'Auslagen prüfen' : 'Meine Auslagen' }}</h2>
        <Button v-if="data && mode === 'personal'" :disabled="busy" @click="edit()"
          >Auslage einreichen</Button
        >
        <Button
          v-if="data"
          :disabled="busy || JSON.stringify(form) !== JSON.stringify(applied)"
          variant="outline"
          @click="exportCsv"
          >Auslagen als CSV</Button
        >
      </div>
      <form class="space-y-2" @submit.prevent="apply">
        <div class="flex flex-wrap gap-2">
          <Button variant="outline" size="sm" :disabled="busy" @click="reset('month')">Monat</Button>
          <Button variant="outline" size="sm" :disabled="busy" @click="reset('quarter')">Quartal</Button>
          <Button variant="outline" size="sm" :disabled="busy" @click="reset()">Jahr</Button>
        </div>
        <fieldset class="grid gap-2 text-sm sm:grid-cols-2 lg:grid-cols-4" :disabled="busy">
          <label>Von<Input v-model="form.p_from" type="date" required /></label>
          <label>Bis<Input v-model="form.p_through" type="date" required /></label>
          <label
            >Status<Select v-model="form.p_state"
              ><option value="">Alle</option>
              <option v-for="item in expenseStates" :key="item" :value="item">
                {{ expenseNames[item] }}
              </option></Select
            ></label
          >
          <label
            >Währung<Select v-model="form.p_currency"
              ><option value="">Alle</option>
              <option v-for="item in financeCurrencies" :key="item">{{ item }}</option></Select
            ></label
          >
          <label v-for="group in groups" :key="group.id"
            >{{ group.name
            }}<Select v-model="form[group.id]"
              ><option value="">Alle</option>
              <option
                v-if="form[group.id] && !group.values.some(([id]) => id === form[group.id])"
                :value="form[group.id]"
              >
                {{ form[group.id] }}
              </option>
              <option v-for="[id, label] in group.values" :key="id" :value="id">{{ label }}</option></Select
            ></label
          >
        </fieldset>
        <p v-if="!valid" role="alert">Bitte einen Zeitraum mit höchstens 366 Tagen wählen.</p>
        <Button type="submit" :disabled="busy || !valid">Auslagen filtern</Button>
      </form>
      <p v-if="saved" role="status">{{ saved }}</p>
      <p v-if="error && !editor" role="alert">{{ error }}</p>
      <AsyncState v-if="!data" :state="state" @retry="retry++" />
      <template v-else>
        <p v-for="total in data.report.totals" :key="total.currency" class="text-sm">
          Beantragt {{ money(total.submitted, total.currency) }} · Freigegeben
          {{ money(total.approved, total.currency) }} · Erstattet {{ money(total.paid, total.currency) }} ·
          Offen {{ money(total.outstanding, total.currency) }}
        </p>
        <p v-if="!data.report.items.length">Keine Auslagen im gewählten Zeitraum.</p>
        <article
          v-for="row in data.report.items.slice(0, limit)"
          :key="row.id"
          class="space-y-2 border-t pt-3 text-sm wrap-anywhere"
        >
          <h3 class="font-semibold">{{ row.title }} · {{ expenseNames[row.state] }}</h3>
          <p>
            {{ invoiceDate(row.spent_on) }} · {{ expenseNames[row.category] }} ·
            {{ money(row.requested_amount, row.currency) }} {{ row.lecturer_name }} {{ row.customer_name }}
          </p>
          <p>{{ row.description }}</p>
          <p v-if="row.review_note">{{ row.review_note }}</p>
          <p v-if="row.approved_amount">
            Freigegeben {{ money(row.approved_amount, row.currency) }} {{ row.invoice_number }}
            {{ row.paid_on ? invoiceDate(row.paid_on) : '' }} {{ row.payment_reference }}
          </p>
          <div class="flex flex-wrap gap-2">
            <Button variant="outline" :disabled="busy" @click="download(row)">Beleg laden</Button>
            <Button v-if="expenseActions(mode, data.actor, row).length" :disabled="busy" @click="edit(row)">{{
              mode === 'personal' ? 'Korrigieren' : 'Auslage bearbeiten'
            }}</Button>
          </div>
        </article>
        <Button v-if="limit < data.report.items.length" variant="outline" @click="limit += 25"
          >Mehr anzeigen</Button
        >
      </template>
      <PanelDrawer
        v-if="editor"
        open
        :title="mode === 'staff' ? 'Auslage bearbeiten' : 'Auslage einreichen'"
        @update:open="close"
      >
        <FinanceExpenseEditor
          v-model="editor"
          :busy="busy"
          :error="error"
          @download="editor.row && download(editor.row)"
          @upload="upload"
          @save="save"
        />
      </PanelDrawer>
    </Card>
  </section>
</template>
