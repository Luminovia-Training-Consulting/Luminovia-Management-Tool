<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, onMounted, reactive, ref, shallowRef } from 'vue'
import { financeError, money, type FinanceError } from '~/lib/finance'
import { financeAccounts, lecturerDetails } from '~/lib/finance-lecturer'
import { saveLecturerFinance } from '~/lib/finance-lecturer-export'
import type { FinanceRequest } from '~/lib/finance-routes'
import { reportUntil } from '~/lib/finance-reports'
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
const props = defineProps<{ request: FinanceRequest; gross: boolean }>()
const monthFormatter = new Intl.DateTimeFormat('de-DE', {
  month: 'long',
  year: 'numeric',
  timeZone: 'UTC',
})
function formatMonth(value: string) {
  const key = value.slice(0, 7)
  const parsed = new Date(key + '-01T00:00:00Z')
  return Number.isNaN(parsed.getTime()) ? key : monthFormatter.format(parsed)
}
function stateBadgeVariant(state: 'upcoming' | 'in_progress' | 'completed') {
  if (state === 'completed') return 'success'
  if (state === 'in_progress') return 'info'
  return 'secondary'
}
const accounts = ref<Awaited<ReturnType<typeof financeAccounts>>>([])
const selected = ref(''),
  search = ref(''),
  busy = ref(false),
  failure = ref<FinanceError>()
const year = new Date().getFullYear()
const period = reactive({ from: year + '-01-01', through: year + '-12-31' })
const result = shallowRef<Awaited<ReturnType<typeof lecturerDetails>>>()
const valid = computed(() => !!selected.value && !!reportUntil(period.from, period.through))
const labels = { upcoming: 'Anstehend', in_progress: 'Laufend', completed: 'Abgeschlossen' }
const active = ref('')
const selection = computed(() => JSON.stringify([period.from, period.through, selected.value]))
const visible = computed(() => (selection.value === active.value ? result.value : undefined))
async function find() {
  if (busy.value) return
  busy.value = true
  failure.value = undefined
  selected.value = ''
  accounts.value = []
  result.value = undefined
  try {
    accounts.value = await financeAccounts(props.request, search.value)
  } catch (error) {
    failure.value = financeError(error)
  } finally {
    busy.value = false
  }
}
async function load(command: 'load' | 'more' | 'csv' | 'json' = 'load') {
  if (
    !valid.value ||
    busy.value ||
    !accounts.value.some((item) => item.id === selected.value) ||
    (command !== 'load' && !visible.value)
  )
    return
  const previous = command === 'more' ? visible.value?.assignments : undefined
  const download = command === 'csv' || command === 'json'
  busy.value = true
  failure.value = undefined
  result.value = undefined
  try {
    const current = await lecturerDetails(
      props.request,
      selected.value,
      period,
      props.gross,
      download,
      previous,
    )
    if (download) saveLecturerFinance(current.report, current.assignments, { ...period }, command)
    result.value = current
    active.value = selection.value
  } catch (error) {
    failure.value = financeError(error)
    if (failure.value === 'denied') {
      accounts.value = []
      selected.value = ''
    }
  } finally {
    busy.value = false
  }
}
onMounted(find)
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
        <div class="flex gap-2">
          <ExportButton format="csv" class="rounded-full" @click="load('csv')">CSV</ExportButton>
          <ExportButton format="json" class="rounded-full" @click="load('json')">JSON</ExportButton>
        </div>
      </div>
      <Card
        v-for="entry in visible.report.totals.currencies"
        :key="entry.currency"
        accent="yellow"
        class="space-y-1 rounded-2xl"
      >
        <h3 class="font-display font-semibold tracking-tight">Honorare · {{ entry.currency }}</h3>
        <p class="tabular-nums">
          Bestätigt {{ money(entry.confirmed_fee, entry.currency) }} · Berechnet
          {{ money(entry.invoiced, entry.currency) }} · Bezahlt {{ money(entry.paid, entry.currency) }} ·
          Offen {{ money(entry.outstanding, entry.currency) }}
        </p>
        <p v-if="entry.gross !== null" class="tabular-nums">
          Auftragswert {{ money(entry.gross, entry.currency) }} · Plattformanteil
          {{ entry.platform !== null ? money(entry.platform, entry.currency) : '–' }}
        </p>
        <p v-if="entry.missing_gross">Fehlende Auftragswerte ({{ entry.missing_gross }})</p>
      </Card>
      <Disclosure label="Monatsübersicht">
        <ul class="grid gap-3 md:grid-cols-2">
          <li
            v-for="month in visible.report.months"
            :key="month.month"
            class="rounded-xl border border-hairline bg-surface-muted/40 p-3.5 text-sm"
          >
            <strong>{{ formatMonth(month.month) }}</strong> · {{ month.sessions }} Termine ·
            {{ month.teaching_minutes }} Min.
            <p v-for="entry in month.currencies" :key="entry.currency" class="tabular-nums">
              {{ entry.currency }} · Honorar {{ money(entry.confirmed_fee, entry.currency) }} · Bezahlt
              {{ money(entry.paid, entry.currency) }} · Offen {{ money(entry.outstanding, entry.currency) }}
            </p>
          </li>
        </ul>
      </Disclosure>
      <p v-if="visible.assignments.summary" class="text-sm text-muted-foreground tabular-nums">
        {{ visible.assignments.summary.assignments }} Aufträge ·
        {{ visible.assignments.summary.upcoming }} anstehend ·
        {{ visible.assignments.summary.in_progress }} laufend ·
        {{ visible.assignments.summary.completed }} abgeschlossen
      </p>
      <Card
        v-for="item in visible.assignments.items"
        :key="item.claim_id"
        accent="yellow"
        class="space-y-1.5 rounded-2xl wrap-anywhere"
      >
        <div class="flex flex-wrap items-center gap-2">
          <h3 class="font-display font-semibold tracking-tight">{{ item.title }}</h3>
          <Badge :variant="stateBadgeVariant(item.state)">{{ labels[item.state] }}</Badge>
        </div>
        <p>
          {{ new Date(item.starts_at).toLocaleDateString('de-DE', { timeZone: visible.report.time_zone }) }} –
          {{ new Date(item.ends_at).toLocaleDateString('de-DE', { timeZone: visible.report.time_zone }) }} ·
          {{ item.sessions }} Termine · {{ item.teaching_minutes }} Min.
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
      <Button v-if="visible.assignments.next_cursor" variant="tinted" shape="pill" @click="load('more')"
        >Weitere Aufträge anzeigen</Button
      >
    </template>
  </section>
</template>
