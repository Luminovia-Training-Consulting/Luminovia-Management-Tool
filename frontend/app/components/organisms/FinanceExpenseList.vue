<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { invoiceDate, money, type FinanceMode } from '~/lib/finance'
import { expenseActions, expenseNames, type Expense, type expenses } from '~/lib/finance-expenses'

export type BulkExpenseAction =
  | { action: 'approve'; rows: Expense[]; note: string }
  | { action: 'rejected'; rows: Expense[]; note: string }
  | { action: 'reimburse'; rows: Expense[]; paidOn: string; reference: string }

const props = defineProps<{
  mode: FinanceMode
  actor: string
  totals: Awaited<ReturnType<typeof expenses>>['totals']
  items: Expense[]
  limit: number
  busy: boolean
}>()

const emit = defineEmits<{
  download: [row: Expense]
  edit: [row: Expense]
  more: []
  bulkAction: [payload: BulkExpenseAction]
}>()

const selectedIds = shallowRef<string[]>([])
const selectedSet = computed(() => new Set(selectedIds.value))
const dialogOpen = ref(false)
const dialogAction = ref<'approve' | 'rejected' | 'reimburse'>('approve')
const dialogNote = ref('')
const dialogPaidOn = ref(new Date().toISOString().slice(0, 10))
const dialogReference = ref('')

function isBulkSelectable(row: Expense): boolean {
  return (
    props.mode === 'staff' &&
    row.lecturer_id !== props.actor &&
    (row.state === 'submitted' || row.state === 'approved')
  )
}

const selectableItems = computed(() => props.items.filter(isBulkSelectable))
const selectedRows = computed(() => selectableItems.value.filter((row) => selectedSet.value.has(row.id)))
const selectedSubmitted = computed(() => selectedRows.value.filter((row) => row.state === 'submitted'))
const selectedApproved = computed(() => selectedRows.value.filter((row) => row.state === 'approved'))
const dialogTargetCount = computed(() =>
  dialogAction.value === 'reimburse' ? selectedApproved.value.length : selectedSubmitted.value.length,
)
const canConfirmDialog = computed(() => {
  if (props.busy || !dialogTargetCount.value) return false
  if (dialogAction.value === 'rejected') return dialogNote.value.trim().length > 0
  if (dialogAction.value === 'reimburse') {
    return (
      Boolean(dialogPaidOn.value) &&
      dialogReference.value.trim().length > 0 &&
      selectedApproved.value.every((row) => dialogPaidOn.value >= row.spent_on)
    )
  }
  return true
})

watch(
  () => props.items,
  (next) => {
    const valid = new Set(next.filter(isBulkSelectable).map((row) => row.id))
    selectedIds.value = selectedIds.value.filter((id) => valid.has(id))
  },
)

function toggleRow(id: string, checked: boolean) {
  const next = new Set(selectedIds.value)
  if (checked) next.add(id)
  else next.delete(id)
  selectedIds.value = [...next]
}

function selectAll() {
  selectedIds.value = selectableItems.value.map((row) => row.id)
}

function clearSelection() {
  selectedIds.value = []
}

function openDialog(action: 'approve' | 'rejected' | 'reimburse') {
  dialogAction.value = action
  dialogNote.value = ''
  dialogPaidOn.value = new Date().toISOString().slice(0, 10)
  dialogReference.value = ''
  dialogOpen.value = true
}

function confirmDialog() {
  if (!canConfirmDialog.value) return
  if (dialogAction.value === 'reimburse') {
    emit('bulkAction', {
      action: 'reimburse',
      rows: [...selectedApproved.value],
      paidOn: dialogPaidOn.value,
      reference: dialogReference.value.trim(),
    })
  } else {
    emit('bulkAction', {
      action: dialogAction.value,
      rows: [...selectedSubmitted.value],
      note: dialogNote.value.trim(),
    })
  }
  dialogOpen.value = false
  selectedIds.value = []
}
</script>

<template>
  <p v-for="total in totals" :key="total.currency" class="text-sm tabular-nums">
    Beantragt {{ money(total.submitted, total.currency) }} · Freigegeben
    {{ money(total.approved, total.currency) }} · Erstattet {{ money(total.paid, total.currency) }} · Offen
    {{ money(total.outstanding, total.currency) }}
  </p>
  <div
    v-if="mode === 'staff' && selectableItems.length"
    class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 text-sm"
  >
    <Badge variant="outline" class="tabular-nums">{{ selectedRows.length }} ausgewählt</Badge>
    <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="selectAll">
      Alle auswählbaren auswählen ({{ selectableItems.length }})
    </Button>
    <Button v-if="selectedRows.length" size="sm" variant="ghost" shape="pill" @click="clearSelection">
      Auswahl aufheben
    </Button>
    <Button
      v-if="selectedSubmitted.length"
      size="sm"
      shape="pill"
      :disabled="busy"
      @click="openDialog('approve')"
    >
      Freigeben ({{ selectedSubmitted.length }})
    </Button>
    <Button
      v-if="selectedSubmitted.length"
      size="sm"
      variant="destructive"
      shape="pill"
      :disabled="busy"
      @click="openDialog('rejected')"
    >
      Ablehnen ({{ selectedSubmitted.length }})
    </Button>
    <Button
      v-if="selectedApproved.length"
      size="sm"
      variant="tinted"
      shape="pill"
      :disabled="busy"
      @click="openDialog('reimburse')"
    >
      Als erstattet markieren ({{ selectedApproved.length }})
    </Button>
  </div>
  <p v-if="!items.length">Keine Auslagen im gewählten Zeitraum.</p>
  <article
    v-for="row in items.slice(0, limit)"
    :key="row.id"
    class="list-row-virtual flex flex-wrap items-start gap-3 border-t pt-3 text-sm wrap-anywhere"
  >
    <Checkbox
      v-if="isBulkSelectable(row)"
      :model-value="selectedSet.has(row.id)"
      :disabled="busy"
      :aria-label="'Auslage ' + row.title + ' auswählen'"
      @update:model-value="toggleRow(row.id, $event)"
    />
    <div class="min-w-0 flex-1 space-y-2">
      <h3 class="font-semibold">{{ row.title }} · {{ expenseNames[row.state] }}</h3>
      <p class="tabular-nums">
        {{ invoiceDate(row.spent_on) }} · {{ expenseNames[row.category] }} ·
        {{ money(row.requested_amount, row.currency) }} {{ row.lecturer_name }} {{ row.customer_name }}
      </p>
      <p>{{ row.description }}</p>
      <p v-if="row.review_note">{{ row.review_note }}</p>
      <p v-if="row.approved_amount" class="tabular-nums">
        Freigegeben {{ money(row.approved_amount, row.currency) }} {{ row.invoice_number }}
        {{ row.paid_on ? invoiceDate(row.paid_on) : '' }} {{ row.payment_reference }}
      </p>
      <div class="flex flex-wrap gap-2">
        <Button variant="outline" :disabled="busy" @click="emit('download', row)">Beleg laden</Button>
        <Button v-if="expenseActions(mode, actor, row).length" :disabled="busy" @click="emit('edit', row)">{{
          mode === 'personal' ? 'Korrigieren' : 'Auslage bearbeiten'
        }}</Button>
      </div>
    </div>
  </article>
  <InfiniteSentinel v-if="limit < items.length && !busy" @visible="emit('more')" />

  <Dialog
    :open="dialogOpen"
    :title="
      dialogAction === 'approve'
        ? 'Auslagen freigeben'
        : dialogAction === 'rejected'
          ? 'Auslagen ablehnen'
          : 'Auslagen als erstattet markieren'
    "
    :description="`${dialogTargetCount} ausgewählte Auslagen`"
    @update:open="!busy && (dialogOpen = $event)"
  >
    <div class="grid gap-3 text-sm">
      <template v-if="dialogAction === 'reimburse'">
        <label class="grid gap-1 font-medium">
          Zahlungsdatum
          <Input v-model="dialogPaidOn" type="date" required :disabled="busy" />
        </label>
        <label class="grid gap-1 font-medium">
          Zahlungsreferenz
          <Input v-model="dialogReference" maxlength="200" required :disabled="busy" />
        </label>
        <p class="text-xs text-muted-foreground">
          Das Zahlungsdatum muss ab dem jeweiligen Ausgabedatum liegen.
        </p>
      </template>
      <label v-else class="grid gap-1 font-medium">
        {{ dialogAction === 'rejected' ? 'Begründung (erforderlich)' : 'Vermerk (optional)' }}
        <Textarea v-model="dialogNote" maxlength="1000" :required="dialogAction === 'rejected'" />
      </label>
    </div>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" shape="pill" :disabled="busy" @click="dialogOpen = false">
          Abbrechen
        </Button>
        <Button
          :variant="dialogAction === 'rejected' ? 'destructive' : 'default'"
          shape="pill"
          :disabled="!canConfirmDialog"
          @click="confirmDialog"
        >
          Bestätigen
        </Button>
      </div>
    </template>
  </Dialog>
</template>
