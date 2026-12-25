<script setup lang="ts">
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
import { accountingAmount } from '~/lib/finance-ledger-schema'
import { reportUntil } from '~/lib/finance-reports'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import FinanceLecturerReport from '~/components/organisms/FinanceLecturerReport.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{ request: FinanceRequest; gross: boolean }>()
function stateBadgeColor(state: 'upcoming' | 'in_progress' | 'completed') {
  if (state === 'completed') return 'success'
  if (state === 'in_progress') return 'info'
  return 'neutral'
}
function decimalToCents(value: string): bigint {
  const cleaned = value.trim().replace(',', '.')
  const match = /^([+-]?)(\d+)(?:\.(\d+))?$/.exec(cleaned)
  if (!match) return 0n
  const sign = match[1] === '-' ? -1n : 1n
  const whole = BigInt(match[2]!)
  const frac = BigInt((match[3] ?? '').padEnd(2, '0').slice(0, 2))
  return sign * (whole * 100n + frac)
}
function formatSignedCents(cents: bigint): string {
  return cents < 0n ? `-${accountingAmount(-cents)}` : accountingAmount(cents)
}
const accounts = shallowRef<Awaited<ReturnType<typeof financeAccounts>>>([])
const accountItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...accounts.value.map((account) => selectItem(account.display_name, account.id)),
])
const selected = ref(''),
  search = ref(''),
  busy = ref(false),
  loadingMore = ref(false),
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
  Object.assign(period, lecturerPeriod(preset, new Date(), visible.value?.report.time_zone ?? 'UTC'))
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
function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv' || format === 'json') exportVisible(format)
  else if (format === 'print') printSummary()
}
async function find() {
  abortActive()
  const ctrl = new AbortController()
  requestController = ctrl
  busy.value = true
  loadingMore.value = false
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
      if (!ctrl.signal.aborted) {
        busy.value = false
        loadingMore.value = false
      }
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
  loadingMore.value = command === 'more'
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
      if (!ctrl.signal.aborted) {
        busy.value = false
        loadingMore.value = false
      }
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
    <UCard :class="[portalCardClass({ accent: 'lilac' }), 'rounded-2xl']" :ui="{ body: 'space-y-3 p-4' }">
      <form class="flex flex-wrap gap-2" @submit.prevent="find">
        <SearchField
          v-model="search"
          label="Lehrkraft suchen"
          placeholder="Lehrkraft suchen"
          maxlength="100"
          :disabled="busy"
          class="min-w-0 flex-1 basis-52"
        />
        <UButton
          type="submit"
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="busy"
        >
          Suchen
        </UButton>
      </form>
      <form v-if="accounts.length" class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="load()">
        <label class="grid min-w-0 flex-1 basis-52 gap-1 font-medium"
          >Lehrkraft<USelect
            :model-value="toSelectValue(selected)"
            :items="accountItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            @update:model-value="selected = fromSelectValue($event)"
        /></label>
        <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium"
          >Von<UInput v-model="period.from" type="date" :disabled="busy"
        /></label>
        <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium"
          >Bis einschließlich<UInput v-model="period.through" type="date" :disabled="busy"
        /></label>
        <UButton
          type="submit"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy || !valid"
        >
          Abrechnung laden
        </UButton>
        <div class="flex w-full flex-wrap gap-2" role="group" aria-label="Zeitraum wählen">
          <UButton
            v-for="(label, preset) in lecturerPresetLabels"
            :key="preset"
            type="button"
            color="primary"
            variant="soft"
            size="sm"
            class="rounded-full ring-1 ring-inset ring-primary/25"
            :disabled="busy"
            @click="applyPreset(preset)"
          >
            {{ label }}
          </UButton>
        </div>
      </form>
    </UCard>
    <UAlert
      v-if="!reportUntil(period.from, period.through)"
      color="warning"
      variant="soft"
      role="alert"
      title="Bitte höchstens 731 Kalendertage auswählen."
    />
    <AsyncState
      v-if="(busy && !loadingMore) || (failure && !visible)"
      :state="failure ?? 'loading'"
      variant="cards"
      :count="3"
      @retry="selected ? load() : find()"
    />
    <AsyncState v-else-if="!accounts.length" state="empty" />
    <template v-else-if="visible">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="font-display text-lg font-semibold tracking-tight">
            {{ visible.report.lecturer.display_name }}
          </h3>
          <p class="text-sm text-muted tabular-nums">
            {{ visible.report.time_zone }} · {{ visible.report.totals.sessions }} Termine ·
            {{ visible.report.totals.teaching_minutes }} Minuten
          </p>
        </div>
        <FinanceExportMenu
          class="print:hidden"
          :options="['csv', 'json', 'print']"
          :label="selectedAssignments.length ? `Exportieren (${selectedAssignments.length})` : 'Exportieren'"
          @select="onExportSelect"
        />
      </div>
      <FinanceLecturerReport :report="visible.report" />
      <p v-if="visible.assignments.summary" class="text-sm text-muted tabular-nums">
        {{ visible.assignments.summary.assignments }} Aufträge ·
        {{ visible.assignments.summary.upcoming }} anstehend ·
        {{ visible.assignments.summary.in_progress }} laufend ·
        {{ visible.assignments.summary.completed }} abgeschlossen
      </p>
      <UCard
        v-if="visible.assignments.items.length"
        :class="[portalCardClass({ accent: 'lilac' }), 'rounded-2xl']"
        :ui="{ body: 'space-y-3 p-4' }"
      >
        <div class="flex flex-wrap items-center gap-2">
          <SearchField
            v-model="assignmentSearch"
            label="Aufträge filtern"
            placeholder="Auftragstitel filtern"
            maxlength="120"
            class="min-w-44 flex-1 basis-52"
          />
          <div class="flex flex-wrap gap-1.5" role="group" aria-label="Auftragsstatus">
            <UButton
              v-for="item in assignmentStates"
              :key="item"
              type="button"
              size="sm"
              class="rounded-full"
              :color="assignmentFilter === item ? 'primary' : 'neutral'"
              :variant="assignmentFilter === item ? 'solid' : 'outline'"
              @click="assignmentFilter = item"
            >
              {{ assignmentStateLabels[item] }}
            </UButton>
          </div>
          <UCheckbox
            v-if="filteredAssignments.length"
            :model-value="
              filteredAssignments.length > 0 && selectedAssignments.length === filteredAssignments.length
            "
            :label="`Alle auswählen (${filteredAssignments.length})`"
            @update:model-value="$event === true ? selectAllAssignments() : clearAssignments()"
          />
        </div>
      </UCard>
      <BulkSelectionBar
        :count="selectedAssignments.length"
        :total="filteredAssignments.length"
        @select-all="selectAllAssignments"
        @clear="clearAssignments"
      >
        <UBadge color="info" variant="soft" class="tabular-nums">{{ selectedTotals.minutes }} Min.</UBadge>
        <UBadge
          v-for="sum in selectedTotals.currencies"
          :key="sum.currency"
          color="neutral"
          variant="outline"
          class="tabular-nums"
        >
          {{ sum.currency }} · Honorar {{ money(sum.fee, sum.currency)
          }}<template v-if="sum.gross !== null">
            · Auftragswert {{ money(sum.gross, sum.currency) }}</template
          >
        </UBadge>
      </BulkSelectionBar>
      <UCard
        v-for="item in filteredAssignments"
        :key="item.claim_id"
        :class="[portalCardClass({ accent: 'yellow' }), 'list-row-virtual rounded-2xl wrap-anywhere']"
        :ui="{ body: 'space-y-1.5 p-5' }"
      >
        <div class="flex flex-wrap items-center gap-2">
          <UCheckbox
            :model-value="selectedClaimSet.has(item.claim_id)"
            :aria-label="'Auftrag ' + item.title + ' auswählen'"
            @update:model-value="toggleClaim(item.claim_id, $event === true)"
          />
          <h3 class="font-display font-semibold tracking-tight">{{ item.title }}</h3>
          <UBadge :color="stateBadgeColor(item.state)" variant="soft">{{ labels[item.state] }}</UBadge>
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
      </UCard>
      <AsyncState
        v-if="visible.assignments.items.length && !filteredAssignments.length"
        state="empty"
        message="Keine Aufträge entsprechen den aktuellen Filtern."
      />
      <div v-if="failure" class="space-y-2">
        <UAlert
          color="error"
          variant="soft"
          role="alert"
          title="Weitere Aufträge konnten nicht geladen werden."
        />
        <UButton color="neutral" variant="outline" size="sm" class="rounded-full" @click="load('more')">
          Erneut versuchen
        </UButton>
      </div>
      <p v-else-if="loadingMore" role="status" class="text-sm text-muted">
        Weitere Aufträge werden geladen …
      </p>
      <InfiniteSentinel v-if="visible.assignments.next_cursor && !busy && !failure" @visible="load('more')" />
    </template>
  </section>
</template>
