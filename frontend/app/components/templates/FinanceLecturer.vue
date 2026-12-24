<script setup lang="ts">
import { DateTime } from 'luxon'
import { computed, onMounted, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import { financeError, money, type FinanceError } from '~/lib/finance'
import { formatDateDe } from '~/lib/format-cache'
import {
  financeAccounts,
  lecturerDetails,
  lecturerPeriod,
  lecturerPresetLabels,
  type LecturerPreset,
} from '~/lib/finance-lecturer'
import { saveLecturerFinance } from '~/lib/finance-lecturer-export'
import type { FinanceRequest } from '~/lib/finance-routes'
import { accountingAmount, accountingCents } from '~/lib/finance-ledger-schema'
import { reportUntil } from '~/lib/finance-reports'
import { Printer } from 'lucide-vue-next'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import FinanceLecturerReport from '~/components/organisms/FinanceLecturerReport.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
const props = defineProps<{ request: FinanceRequest; gross: boolean }>()
function stateBadgeVariant(state: 'upcoming' | 'in_progress' | 'completed') {
  if (state === 'completed') return 'success'
  if (state === 'in_progress') return 'info'
  return 'secondary'
}
function decimalToCents(value: string): bigint {
  const negative = value.startsWith('-')
  const unsigned = negative ? value.slice(1) : value
  const [whole = '0', frac = ''] = unsigned.split('.')
  const normalized = `${whole}.${frac.padEnd(2, '0').slice(0, 2)}`
  const cents = accountingCents(normalized)
  return negative ? -cents : cents
}
function formatSignedCents(cents: bigint): string {
  return cents < 0n ? `-${accountingAmount(-cents)}` : accountingAmount(cents)
}
const accounts = shallowRef<Awaited<ReturnType<typeof financeAccounts>>>([])
const selected = ref(''),
  search = ref(''),
  busy = ref(false),
  failure = ref<FinanceError>()
const year = new Date().getFullYear()
const period = reactive({ from: year + '-01-01', through: year + '-12-31' })
const result = shallowRef<Awaited<ReturnType<typeof lecturerDetails>>>()
const valid = computed(() => !!selected.value && !!reportUntil(period.from, period.through))
const labels = { upcoming: 'Anstehend', in_progress: 'Laufend', completed: 'Abgeschlossen' }
const assignmentStates = ['all', 'upcoming', 'in_progress', 'completed'] as const
type AssignmentFilter = (typeof assignmentStates)[number]
const assignmentStateLabels: Record<AssignmentFilter, string> = {
  all: 'Alle',
  upcoming: 'Anstehend',
  in_progress: 'Laufend',
  completed: 'Abgeschlossen',
}
const assignmentSearch = ref('')
const assignmentFilter = ref<AssignmentFilter>('all')
const selectedClaimIds = shallowRef<string[]>([])
const selectedClaimSet = computed(() => new Set(selectedClaimIds.value))
const active = ref('')
const selection = computed(() => JSON.stringify([period.from, period.through, selected.value]))
const visible = computed(() => (selection.value === active.value ? result.value : undefined))
const filteredAssignments = computed(() => {
  const list = visible.value?.assignments.items ?? []
  const term = assignmentSearch.value.trim().toLocaleLowerCase('de')
  return list.filter((item) => {
    if (assignmentFilter.value !== 'all' && item.state !== assignmentFilter.value) return false
    if (!term) return true
    return [item.title, labels[item.state], item.currency].join(' ').toLocaleLowerCase('de').includes(term)
  })
})
const selectedAssignments = computed(() =>
  filteredAssignments.value.filter((item) => selectedClaimSet.value.has(item.claim_id)),
)
const selectedTotals = computed(() => {
  let minutes = 0
  const byCurrency = new Map<
    Awaited<ReturnType<typeof lecturerDetails>>['assignments']['items'][number]['currency'],
    { fee: bigint; gross: bigint; hasGross: boolean }
  >()
  for (const item of selectedAssignments.value) {
    minutes += item.teaching_minutes
    const entry = byCurrency.get(item.currency) ?? { fee: 0n, gross: 0n, hasGross: false }
    entry.fee += decimalToCents(item.confirmed_fee)
    if (item.gross !== null) {
      entry.gross += decimalToCents(item.gross)
      entry.hasGross = true
    }
    byCurrency.set(item.currency, entry)
  }
  return {
    minutes,
    currencies: [...byCurrency.entries()].map(([currency, entry]) => ({
      currency,
      fee: formatSignedCents(entry.fee),
      gross: entry.hasGross ? formatSignedCents(entry.gross) : null,
    })),
  }
})
watch(visible, () => {
  selectedClaimIds.value = []
  assignmentSearch.value = ''
  assignmentFilter.value = 'all'
})
watch(filteredAssignments, (next) => {
  const validIds = new Set(next.map((item) => item.claim_id))
  selectedClaimIds.value = selectedClaimIds.value.filter((id) => validIds.has(id))
})
function toggleClaim(id: string, checked: boolean) {
  const next = new Set(selectedClaimIds.value)
  if (checked) next.add(id)
  else next.delete(id)
  selectedClaimIds.value = [...next]
}
function selectAllAssignments() {
  selectedClaimIds.value = filteredAssignments.value.map((item) => item.claim_id)
}
function clearAssignments() {
  selectedClaimIds.value = []
}
let requestController: AbortController | undefined
function abortActive() {
  requestController?.abort()
  requestController = undefined
}
onScopeDispose(abortActive)
function applyPreset(preset: LecturerPreset) {
  Object.assign(
    period,
    lecturerPeriod(preset, DateTime.now().setZone(visible.value?.report.time_zone ?? 'UTC')),
  )
  if (valid.value) void load()
}
function exportVisible(format: 'csv' | 'json') {
  if (!visible.value) return
  const targets = selectedAssignments.value.length ? selectedAssignments.value : filteredAssignments.value
  saveLecturerFinance(
    visible.value.report,
    { ...visible.value.assignments, items: targets },
    { ...period },
    format,
  )
}
function printSummary() {
  window.print()
}
async function find() {
  abortActive()
  const ctrl = new AbortController()
  requestController = ctrl
  busy.value = true
  failure.value = undefined
  selected.value = ''
  accounts.value = []
  result.value = undefined
  active.value = ''
  try {
    const nextAccounts = await financeAccounts(props.request, search.value)
    if (ctrl.signal.aborted) return
    accounts.value = nextAccounts
  } catch (error) {
    if (!ctrl.signal.aborted) failure.value = financeError(error)
  } finally {
    if (requestController === ctrl) {
      requestController = undefined
      if (!ctrl.signal.aborted) busy.value = false
    }
  }
}
async function load(command: 'load' | 'more' = 'load') {
  if (
    !valid.value ||
    busy.value ||
    !accounts.value.some((item) => item.id === selected.value) ||
    (command !== 'load' && !visible.value)
  )
    return
  const previous = command === 'more' ? visible.value?.assignments : undefined
  abortActive()
  const ctrl = new AbortController()
  requestController = ctrl
  busy.value = true
  failure.value = undefined
  if (command === 'load') result.value = undefined
  try {
    const current = await lecturerDetails(props.request, selected.value, period, props.gross, false, previous)
    if (ctrl.signal.aborted) return
    result.value = current
    active.value = selection.value
  } catch (error) {
    if (ctrl.signal.aborted) return
    failure.value = financeError(error)
    if (failure.value === 'denied') {
      accounts.value = []
      selected.value = ''
    }
  } finally {
    if (requestController === ctrl) {
      requestController = undefined
      if (!ctrl.signal.aborted) busy.value = false
    }
  }
}
watch(
  () => props.request,
  () => {
    void find()
  },
)
onMounted(() => {
  void find()
})
</script>
<template>
  <section class="space-y-4" aria-label="Abrechnung je Lehrkraft">
    <Card accent="lilac" class="space-y-3 rounded-2xl p-4">
      <form @submit.prevent="find" class="flex flex-wrap gap-2">
        <SearchField
          label="Lehrkraft suchen"
          v-model="search"
          placeholder="Lehrkraft suchen"
          maxlength="100"
          :disabled="busy"
          class="min-w-0 flex-1 basis-52"
        />
        <Button type="submit" variant="tinted" shape="pill" :disabled="busy">Suchen</Button>
      </form>
      <form v-if="accounts.length" @submit.prevent="load()" class="flex flex-wrap items-end gap-3 text-sm">
        <label class="grid min-w-0 flex-1 basis-52 gap-1 font-medium"
          >Lehrkraft<Select v-model="selected" :disabled="busy"
            ><option value="">Bitte auswählen</option>
            <option v-for="account in accounts" :key="account.id" :value="account.id">
              {{ account.display_name }}
            </option></Select
          ></label
        >
        <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium"
          >Von<Input type="date" v-model="period.from" :disabled="busy"
        /></label>
        <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium"
          >Bis einschließlich<Input type="date" v-model="period.through" :disabled="busy"
        /></label>
        <Button type="submit" shape="pill" :disabled="busy || !valid">Abrechnung laden</Button>
        <div class="flex w-full flex-wrap gap-2" role="group" aria-label="Zeitraum wählen">
          <Button
            v-for="(label, preset) in lecturerPresetLabels"
            :key="preset"
            type="button"
            variant="tinted"
            shape="pill"
            size="sm"
            :disabled="busy"
            @click="applyPreset(preset)"
            >{{ label }}</Button
          >
        </div>
      </form>
    </Card>
    <Alert v-if="!reportUntil(period.from, period.through)" tone="warning" role="alert">
      Bitte höchstens 731 Kalendertage auswählen.
    </Alert>
    <AsyncState v-if="busy || failure" :state="failure ?? 'loading'" @retry="selected ? load() : find()" />
    <AsyncState v-else-if="!accounts.length" state="empty" />
    <template v-else-if="visible">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="font-display text-lg font-semibold tracking-tight">
            {{ visible.report.lecturer.display_name }}
          </h3>
          <p class="text-sm text-muted-foreground tabular-nums">
            {{ visible.report.time_zone }} · {{ visible.report.totals.sessions }} Termine ·
            {{ visible.report.totals.teaching_minutes }} Minuten
          </p>
        </div>
        <div class="flex flex-wrap gap-2">
          <ExportButton format="csv" class="rounded-full" @click="exportVisible('csv')">
            {{ selectedAssignments.length ? `CSV (${selectedAssignments.length})` : 'CSV' }}
          </ExportButton>
          <ExportButton format="json" class="rounded-full" @click="exportVisible('json')">
            {{ selectedAssignments.length ? `JSON (${selectedAssignments.length})` : 'JSON' }}
          </ExportButton>
          <Button
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            class="print:hidden"
            @click="printSummary"
          >
            <Printer aria-hidden="true" />Drucken
          </Button>
        </div>
      </div>
      <FinanceLecturerReport :report="visible.report" />
      <p v-if="visible.assignments.summary" class="text-sm text-muted-foreground tabular-nums">
        {{ visible.assignments.summary.assignments }} Aufträge ·
        {{ visible.assignments.summary.upcoming }} anstehend ·
        {{ visible.assignments.summary.in_progress }} laufend ·
        {{ visible.assignments.summary.completed }} abgeschlossen
      </p>
      <Card v-if="visible.assignments.items.length" accent="lilac" class="space-y-3 rounded-2xl p-4">
        <div class="flex flex-wrap items-center gap-2">
          <SearchField
            v-model="assignmentSearch"
            label="Aufträge filtern"
            placeholder="Auftragstitel filtern"
            maxlength="120"
            class="min-w-44 flex-1 basis-52"
          />
          <div class="flex flex-wrap gap-1.5" role="group" aria-label="Auftragsstatus">
            <Button
              v-for="item in assignmentStates"
              :key="item"
              type="button"
              size="sm"
              shape="pill"
              :variant="assignmentFilter === item ? 'default' : 'outline'"
              @click="assignmentFilter = item"
            >
              {{ assignmentStateLabels[item] }}
            </Button>
          </div>
        </div>
        <div class="flex flex-wrap items-center gap-2 text-xs">
          <Badge variant="outline" class="tabular-nums">{{ selectedAssignments.length }} ausgewählt</Badge>
          <Button
            v-if="filteredAssignments.length"
            type="button"
            size="sm"
            variant="outline"
            shape="pill"
            @click="selectAllAssignments"
          >
            Alle auswählen ({{ filteredAssignments.length }})
          </Button>
          <Button
            v-if="selectedAssignments.length"
            type="button"
            size="sm"
            variant="ghost"
            shape="pill"
            @click="clearAssignments"
          >
            Auswahl aufheben
          </Button>
          <template v-if="selectedAssignments.length">
            <Badge variant="info" class="tabular-nums">{{ selectedTotals.minutes }} Min.</Badge>
            <Badge
              v-for="sum in selectedTotals.currencies"
              :key="sum.currency"
              variant="neutral"
              class="tabular-nums"
            >
              {{ sum.currency }} · Honorar {{ money(sum.fee, sum.currency)
              }}<template v-if="sum.gross !== null">
                · Auftragswert {{ money(sum.gross, sum.currency) }}</template
              >
            </Badge>
          </template>
        </div>
      </Card>
      <Card
        v-for="item in filteredAssignments"
        :key="item.claim_id"
        accent="yellow"
        class="list-row-virtual space-y-1.5 rounded-2xl wrap-anywhere"
      >
        <div class="flex flex-wrap items-center gap-2">
          <Checkbox
            :model-value="selectedClaimSet.has(item.claim_id)"
            :aria-label="'Auftrag ' + item.title + ' auswählen'"
            @update:model-value="toggleClaim(item.claim_id, $event)"
          />
          <h3 class="font-display font-semibold tracking-tight">{{ item.title }}</h3>
          <Badge :variant="stateBadgeVariant(item.state)">{{ labels[item.state] }}</Badge>
        </div>
        <p>
          {{ formatDateDe(item.starts_at, visible.report.time_zone) }} –
          {{ formatDateDe(item.ends_at, visible.report.time_zone) }} · {{ item.sessions }} Termine ·
          {{ item.teaching_minutes }} Min.
        </p>
        <p class="tabular-nums">
          Honorar {{ money(item.confirmed_fee, item.currency) }}
          {{ item.fee_in_period ? '' : '(außerhalb des Zeitraums)' }}
        </p>
        <p v-if="item.gross !== null" class="tabular-nums">
          Auftragswert {{ money(item.gross, item.currency) }} · Plattformanteil
          {{ item.platform !== null ? money(item.platform, item.currency) : '–' }}
        </p>
      </Card>
      <AsyncState
        v-if="visible.assignments.items.length && !filteredAssignments.length"
        state="empty"
        message="Keine Aufträge entsprechen den aktuellen Filtern."
      />
      <InfiniteSentinel v-if="visible.assignments.next_cursor && !busy" @visible="load('more')" />
    </template>
  </section>
</template>
