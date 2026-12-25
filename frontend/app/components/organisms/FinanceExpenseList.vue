<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import { invoiceDate, money, type FinanceMode } from '~/lib/finance'
import { expenseActions, expenseNames, type Expense, type expenses } from '~/lib/finance-expenses'
import { accountingAmount } from '~/lib/finance-ledger-schema'

function parseDecimalToCents(value: string): bigint {
  const cleaned = value.trim().replace(',', '.')
  const match = /^([+-]?)(\d+)(?:\.(\d+))?$/.exec(cleaned)
  if (!match) return 0n
  const sign = match[1] === '-' ? -1n : 1n
  const whole = BigInt(match[2]!)
  const frac = BigInt((match[3] ?? '').padEnd(2, '0').slice(0, 2))
  return sign * (whole * 100n + frac)
}

function formatCents(cents: bigint): string {
  return cents < 0n ? `-${accountingAmount(-cents)}` : accountingAmount(cents)
}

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
  selectionChange: [rows: Expense[]]
}>()

const search = ref('')
const selectedIds = shallowRef<string[]>([])
const selectedSet = computed(() => new Set(selectedIds.value))
const dialogOpen = ref(false)
const dialogAction = ref<'approve' | 'rejected' | 'reimburse'>('approve')
const dialogNote = ref('')
const dialogPaidOn = ref(new Date().toISOString().slice(0, 10))
const dialogReference = ref('')
const copiedKey = ref('')
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copiedTimer))

async function copyText(text: string | null | undefined, key: string) {
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    copiedKey.value = key
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 1800)
  } catch {
    copiedKey.value = ''
  }
}

function isBulkSelectable(row: Expense): boolean {
  return (
    props.mode === 'staff' &&
    row.lecturer_id !== props.actor &&
    (row.state === 'submitted' || row.state === 'approved')
  )
}

const filteredItems = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return props.items.filter((row) => {
    if (!term) return true
    return [
      row.title,
      row.description,
      row.lecturer_name,
      row.customer_name,
      expenseNames[row.category],
      expenseNames[row.state],
      row.invoice_number ?? '',
      row.payment_reference ?? '',
    ]
      .join(' ')
      .toLocaleLowerCase('de')
      .includes(term)
  })
})

const selectedRows = computed(() => filteredItems.value.filter((row) => selectedSet.value.has(row.id)))
const selectedSubmitted = computed(() =>
  selectedRows.value.filter((row) => isBulkSelectable(row) && row.state === 'submitted'),
)
const selectedApproved = computed(() =>
  selectedRows.value.filter((row) => isBulkSelectable(row) && row.state === 'approved'),
)
const selectedCurrencyTotals = computed(() => {
  const byCurrency = new Map<Expense['currency'], { requested: bigint; approved: bigint }>()
  for (const row of selectedRows.value) {
    const entry = byCurrency.get(row.currency) ?? { requested: 0n, approved: 0n }
    entry.requested += parseDecimalToCents(row.requested_amount)
    if (row.approved_amount) entry.approved += parseDecimalToCents(row.approved_amount)
    byCurrency.set(row.currency, entry)
  }
  return [...byCurrency.entries()].map(([currency, sums]) => ({
    currency,
    requested: formatCents(sums.requested),
    approved: formatCents(sums.approved),
  }))
})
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
    const valid = new Set(next.map((row) => row.id))
    const pruned = selectedIds.value.filter((id) => valid.has(id))
    if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
  },
)
watch(selectedRows, (next) => emit('selectionChange', next))

function toggleRow(id: string, checked: boolean) {
  const next = new Set(selectedIds.value)
  if (checked) next.add(id)
  else next.delete(id)
  selectedIds.value = [...next]
}

function selectAll() {
  selectedIds.value = filteredItems.value.map((row) => row.id)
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
}
</script>

<template>
  <p v-for="total in totals" :key="total.currency" class="text-sm tabular-nums">
    Beantragt {{ money(total.submitted, total.currency) }} · Freigegeben
    {{ money(total.approved, total.currency) }} · Erstattet {{ money(total.paid, total.currency) }} · Offen
    {{ money(total.outstanding, total.currency) }}
  </p>
  <div v-if="items.length" class="flex flex-wrap items-center gap-3">
    <SearchField
      v-model="search"
      label="Auslagen filtern"
      placeholder="Titel, Beschreibung, Referenz …"
      maxlength="120"
      class="min-w-44 flex-1 basis-52"
    />
    <UCheckbox
      v-if="filteredItems.length"
      :label="'Alle auswählen (' + filteredItems.length + ')'"
      :model-value="filteredItems.length > 0 && selectedRows.length === filteredItems.length"
      :disabled="busy"
      @update:model-value="$event === true ? selectAll() : clearSelection()"
    />
  </div>
  <BulkSelectionBar
    :count="selectedRows.length"
    :total="filteredItems.length"
    :busy="busy"
    @select-all="selectAll"
    @clear="clearSelection"
  >
    <template v-if="selectedCurrencyTotals.length">
      <UBadge
        v-for="sum in selectedCurrencyTotals"
        :key="sum.currency"
        color="neutral"
        variant="outline"
        class="tabular-nums"
      >
        {{ sum.currency }} · Beantragt {{ money(sum.requested, sum.currency) }} · Freigegeben
        {{ money(sum.approved, sum.currency) }}
      </UBadge>
    </template>
    <template #actions>
      <UButton
        v-if="mode === 'staff' && selectedSubmitted.length"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="openDialog('approve')"
      >
        Freigeben ({{ selectedSubmitted.length }})
      </UButton>
      <UButton
        v-if="mode === 'staff' && selectedSubmitted.length"
        size="sm"
        color="error"
        variant="solid"
        class="rounded-full"
        :disabled="busy"
        @click="openDialog('rejected')"
      >
        Ablehnen ({{ selectedSubmitted.length }})
      </UButton>
      <UButton
        v-if="mode === 'staff' && selectedApproved.length"
        size="sm"
        color="primary"
        variant="soft"
        class="rounded-full"
        :disabled="busy"
        @click="openDialog('reimburse')"
      >
        Als erstattet markieren ({{ selectedApproved.length }})
      </UButton>
    </template>
  </BulkSelectionBar>
  <p v-if="!items.length">Keine Auslagen im gewählten Zeitraum.</p>
  <p v-else-if="!filteredItems.length" class="text-sm text-muted">
    Keine Auslagen entsprechen den aktuellen Filtern.
  </p>
  <article
    v-for="row in filteredItems.slice(0, limit)"
    :key="row.id"
    class="list-row-virtual flex flex-wrap items-start gap-3 border-t pt-3 text-sm wrap-anywhere"
  >
    <UCheckbox
      :model-value="selectedSet.has(row.id)"
      :disabled="busy"
      :aria-label="'Auslage ' + row.title + ' auswählen'"
      @update:model-value="toggleRow(row.id, $event === true)"
    />
    <div class="min-w-0 flex-1 space-y-2">
      <h3 class="font-semibold">{{ row.title }} · {{ expenseNames[row.state] }}</h3>
      <p class="tabular-nums">
        {{ invoiceDate(row.spent_on) }} · {{ expenseNames[row.category] }} ·
        {{ money(row.requested_amount, row.currency) }} {{ row.lecturer_name }} {{ row.customer_name }}
      </p>
      <p>{{ row.description }}</p>
      <p v-if="row.review_note">{{ row.review_note }}</p>
      <p v-if="row.approved_amount" class="flex flex-wrap items-center gap-1.5 tabular-nums">
        <span>Freigegeben {{ money(row.approved_amount, row.currency) }}</span>
        <span v-if="row.invoice_number" class="inline-flex items-center gap-1">
          <span>{{ row.invoice_number }}</span>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="xs"
            square
            :icon="copiedKey === 'inv-' + row.id ? 'i-lucide-check' : 'i-lucide-copy'"
            class="size-6 min-h-0 rounded-full p-0"
            :aria-label="'Rechnungsnummer ' + row.invoice_number + ' kopieren'"
            @click="copyText(row.invoice_number, 'inv-' + row.id)"
          />
        </span>
        <span v-if="row.paid_on">{{ invoiceDate(row.paid_on) }}</span>
        <span v-if="row.payment_reference" class="inline-flex items-center gap-1">
          <span>{{ row.payment_reference }}</span>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="xs"
            square
            :icon="copiedKey === 'ref-' + row.id ? 'i-lucide-check' : 'i-lucide-copy'"
            class="size-6 min-h-0 rounded-full p-0"
            :aria-label="'Zahlungsreferenz ' + row.payment_reference + ' kopieren'"
            @click="copyText(row.payment_reference, 'ref-' + row.id)"
          />
        </span>
      </p>
      <div class="flex flex-wrap gap-2">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="emit('download', row)"
          >Beleg laden</UButton
        >
        <UButton v-if="expenseActions(mode, actor, row).length" :disabled="busy" @click="emit('edit', row)">{{
          mode === 'personal' ? 'Korrigieren' : 'Auslage bearbeiten'
        }}</UButton>
      </div>
    </div>
  </article>
  <InfiniteSentinel v-if="limit < filteredItems.length && !busy" @visible="emit('more')" />

  <UModal
    :open="dialogOpen"
    :dismissible="!busy"
    :close="!busy"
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
    <template #body>
      <div class="grid gap-3 text-sm">
        <template v-if="dialogAction === 'reimburse'">
          <label class="grid gap-1 font-medium">
            Zahlungsdatum
            <UInput v-model="dialogPaidOn" type="date" required :disabled="busy" />
          </label>
          <label class="grid gap-1 font-medium">
            Zahlungsreferenz
            <UInput v-model="dialogReference" maxlength="200" required :disabled="busy" />
          </label>
          <p class="text-xs text-muted">Das Zahlungsdatum muss ab dem jeweiligen Ausgabedatum liegen.</p>
        </template>
        <label v-else class="grid gap-1 font-medium">
          {{ dialogAction === 'rejected' ? 'Begründung (erforderlich)' : 'Vermerk (optional)' }}
          <UTextarea v-model="dialogNote" maxlength="1000" :required="dialogAction === 'rejected'" />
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
          @click="dialogOpen = false"
        >
          Abbrechen
        </UButton>
        <UButton
          :color="dialogAction === 'rejected' ? 'error' : 'primary'"
          class="rounded-full"
          :disabled="!canConfirmDialog"
          @click="confirmDialog"
        >
          Bestätigen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
