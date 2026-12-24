<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import type { AdminContext } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { money } from '~/lib/finance'
import { getNumberFormatter } from '~/lib/format-cache'
import { invalidateDomainQueries } from '~/lib/query-client'
import {
  trainingReport,
  assignees,
  escalate,
  acknowledge,
  type Period,
  type Training,
  type TrainingIssue,
  type Staff,
} from '~/lib/control'
import ExportButton from '~/components/atoms/ExportButton.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Input from '~/components/ui/Input.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
const props = withDefaults(defineProps<{ ctx: AdminContext; period: Period; embedded?: boolean }>(), {
  embedded: false,
})
let activeController: AbortController | undefined
onScopeDispose(() => activeController?.abort())
const report = shallowRef<Training>(),
  staff = shallowRef<Staff>([])
const filters = ref({ organisation: '', topic: '' })
const issueSearch = ref('')
const issueStatus = ref<'all' | 'acknowledged' | 'unacknowledged' | 'open' | 'doing' | 'done'>('all')
const draft = ref({ assignee: props.ctx.session.user.id, reason: '', deadline: '' })
const busy = ref(false),
  error = ref(false),
  warning = ref(''),
  show = ref(false),
  selected = shallowRef<TrainingIssue>()
const numberFormat = getNumberFormatter('de-DE', {})
const hourFormat = getNumberFormatter('de-DE', { minimumFractionDigits: 1, maximumFractionDigits: 1 })
function formatMinutes(minutes: number) {
  return `${numberFormat.format(minutes)} Min.`
}
function formatHoursHint(minutes: number) {
  return `${hourFormat.format(minutes / 60)} Std.`
}
const labels = {
  staffing: 'Besetzung',
  delivery: 'Durchführung',
  agreement: 'Vertrag',
  qualification: 'Qualifikation',
  preparation: 'Vorbereitung',
}
const states = { open: 'Offen', doing: 'In Bearbeitung', done: 'Erledigt' }
const issues = computed(() => {
  const term = issueSearch.value.trim().toLocaleLowerCase('de')
  const includeAcknowledged = show.value || issueStatus.value === 'acknowledged'
  return (
    report.value?.operations?.issues.filter((i) => {
      if (!(includeAcknowledged || !i.acknowledged || (i.escalation && i.escalation.state !== 'done'))) {
        return false
      }
      if (issueStatus.value === 'acknowledged' && !i.acknowledged) return false
      if (issueStatus.value === 'unacknowledged' && i.acknowledged) return false
      if (
        (issueStatus.value === 'open' || issueStatus.value === 'doing' || issueStatus.value === 'done') &&
        i.escalation?.state !== issueStatus.value
      ) {
        return false
      }
      if (!term) return true
      return [i.title, labels[i.code], i.escalation?.assignee ?? ''].some((text) =>
        text.toLocaleLowerCase('de').includes(term),
      )
    }) ?? []
  )
})
function exportIssuesCsv() {
  if (!report.value || !issues.value.length) return
  const zone = report.value.time_zone
  downloadCsv(
    `luminovia-trainingssteuerung-${props.period.from}-${props.period.until}.csv`,
    ['Kurs', 'Hinweis', 'Start', 'Bestätigt', 'Eskalation', 'Zuständig', 'Frist'],
    issues.value.map((i) => [
      i.title,
      labels[i.code],
      dateTime(i.starts_at, 'de', zone),
      i.acknowledged ? 'Ja' : 'Nein',
      i.escalation ? states[i.escalation.state] : '',
      i.escalation?.assignee ?? '',
      i.escalation?.due_at ? dateTime(i.escalation.due_at, 'de', zone) : '',
    ]),
  )
}
async function load(change?: (ctx: AdminContext) => Promise<unknown>) {
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
  busy.value = true
  error.value = false
  warning.value = ''
  try {
    if (change) {
      await change(ctx)
      invalidateDomainQueries('course-', 'dashboard')
    }
    if (ctx.signal.aborted) return
    selected.value = undefined
    report.value = await trainingReport(ctx, props.period, filters.value)
  } catch (e) {
    if (ctx.signal.aborted) return
    if (e instanceof Error && e.message === 'deadline')
      warning.value =
        'Zuständigkeit und Frist prüfen. Die Frist muss in der Zukunft und spätestens am Kursstart liegen.'
    else error.value = true
  } finally {
    if (activeController === controller) busy.value = false
  }
}
async function start(issue: TrainingIssue) {
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
  busy.value = true
  try {
    staff.value = await assignees(ctx)
    if (ctx.signal.aborted) return
    selected.value = issue
    draft.value = {
      assignee: staff.value.some((row) => row.id === ctx.session.user.id) ? ctx.session.user.id : '',
      reason: '',
      deadline: '',
    }
    warning.value = ''
  } catch {
    if (!ctx.signal.aborted) error.value = true
  } finally {
    if (activeController === controller) busy.value = false
  }
}
function submit() {
  const row = selected.value,
    data = report.value
  if (!row || !data) return
  void load((ctx) =>
    escalate(ctx, row, props.period, filters.value, data.time_zone, staff.value, draft.value),
  )
}
watch(
  [() => props.period.from, () => props.period.until],
  () => {
    void load()
  },
  { immediate: true },
)
</script>
<template>
  <component
    :is="embedded ? 'div' : Card"
    v-bind="embedded ? {} : { accent: 'lilac' }"
    :class="embedded ? 'grid gap-4 text-sm' : 'grid gap-4 rounded-2xl p-5 text-sm'"
  >
    <div
      v-if="!embedded || report?.operations?.issues.length"
      class="flex flex-wrap items-center justify-between gap-2"
    >
      <h2 v-if="!embedded" class="font-display text-lg font-semibold tracking-tight">Trainingssteuerung</h2>
      <ExportButton
        v-if="report?.operations?.issues.length"
        format="csv"
        :disabled="!issues.length"
        @click="exportIssuesCsv"
      >
        CSV
      </ExportButton>
    </div>
    <AsyncState v-if="error" state="unavailable" @retry="load()" />
    <AsyncState v-else-if="!report" state="loading" />
    <template v-else>
      <div class="grid gap-3 md:grid-cols-2">
        <label class="grid gap-1 font-medium"
          >Unternehmen<Select v-model="filters.organisation" :disabled="busy" @change="load()"
            ><option value="">Alle Unternehmen</option>
            <option v-for="row in report.filters.organisations" :key="row.id" :value="row.id">
              {{ row.name }}
            </option></Select
          ></label
        >
        <label class="grid gap-1 font-medium"
          >Thema<Select v-model="filters.topic" :disabled="busy" @change="load()"
            ><option value="">Alle Themen</option>
            <option v-for="row in report.filters.topics" :key="row.id" :value="row.id">
              {{ row.label_de || row.label_en }}
            </option></Select
          ></label
        >
      </div>
      <template v-if="report.operations">
        <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-5" aria-label="Trainingskennzahlen">
          <FinanceKpi tone="blue" label="Geplant" :value="numberFormat.format(report.operations.upcoming)" />
          <FinanceKpi tone="mint" label="Aktiv" :value="numberFormat.format(report.operations.active)" />
          <FinanceKpi
            tone="peach"
            label="Unbesetzt"
            :value="numberFormat.format(report.operations.unstaffed)"
          />
          <FinanceKpi
            tone="yellow"
            label="Teilweise besetzt"
            :value="numberFormat.format(report.operations.partly_staffed)"
          />
          <FinanceKpi
            tone="pink"
            label="Handlungsbedarf"
            :value="numberFormat.format(report.operations.attention)"
          />
        </div>
        <div class="grid gap-3 sm:grid-cols-2" aria-label="Unterrichtsvolumen">
          <FinanceKpi
            tone="mint"
            label="Zugewiesene Minuten"
            :value="formatMinutes(report.operations.assigned_minutes)"
            :hint="formatHoursHint(report.operations.assigned_minutes)"
          />
          <FinanceKpi
            tone="peach"
            label="Offene Minuten"
            :value="formatMinutes(report.operations.unassigned_minutes)"
            :hint="formatHoursHint(report.operations.unassigned_minutes)"
          />
        </div>
        <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
          <SearchField
            v-model="issueSearch"
            label="Hinweise durchsuchen"
            placeholder="Kurs, Hinweisart oder zuständige Person"
          />
          <Select v-model="issueStatus" aria-label="Hinweisstatus filtern">
            <option value="all">Alle Hinweise</option>
            <option value="unacknowledged">Nicht bestätigt</option>
            <option value="acknowledged">Bestätigt</option>
            <option value="open">Eskalation: Offen</option>
            <option value="doing">Eskalation: In Bearbeitung</option>
            <option value="done">Eskalation: Erledigt</option>
          </Select>
        </div>
        <Checkbox v-model="show">Bestätigte Hinweise anzeigen</Checkbox>
        <p v-if="!issues.length" class="text-xs text-muted-foreground">
          Keine Hinweise für die aktuelle Filterung.
        </p>
        <div
          v-for="issue in issues"
          :key="issue.run_id + issue.code"
          class="list-row-virtual grid gap-2 border-t border-hairline/80 pt-3"
        >
          <div class="flex flex-wrap items-center gap-2">
            <NuxtLink
              class="font-medium underline"
              :to="issue.code === 'staffing' ? '/courses?run=' + issue.run_id : '/readiness/' + issue.run_id"
              >{{ issue.title }}</NuxtLink
            >
            <Badge variant="neutral">{{ labels[issue.code] }}</Badge>
            <Badge v-if="issue.acknowledged" variant="success">Bestätigt</Badge>
            <Badge
              v-if="issue.escalation"
              :variant="issue.escalation.state === 'done' ? 'success' : 'warning'"
            >
              {{ states[issue.escalation.state] }}
            </Badge>
          </div>
          <p class="text-muted-foreground tabular-nums">
            {{ dateTime(issue.starts_at, 'de', report.time_zone) }}
          </p>
          <NuxtLink
            v-if="issue.escalation"
            :to="{ path: '/workbench', query: { escalation: issue.escalation.id } }"
            class="underline tabular-nums"
            >{{ issue.escalation.assignee }} · {{ states[issue.escalation.state] }}
            {{
              issue.escalation.due_at ? ' · ' + dateTime(issue.escalation.due_at, 'de', report.time_zone) : ''
            }}</NuxtLink
          >
          <div class="flex flex-wrap gap-2">
            <Button
              variant="outline"
              shape="pill"
              :disabled="busy"
              @click="load((ctx) => acknowledge(ctx, issue))"
              >{{ issue.acknowledged ? 'Bestätigung zurücknehmen' : 'Hinweis bestätigen' }}</Button
            >
            <Button
              v-if="!issue.escalation"
              variant="outline"
              shape="pill"
              :disabled="busy || Date.parse(issue.starts_at) <= Date.now()"
              @click="start(issue)"
              >Eskalieren</Button
            >
          </div>
          <form v-if="selected === issue" class="grid gap-2" @submit.prevent="submit">
            <label class="grid gap-1 font-medium"
              >Zuständig<Select v-model="draft.assignee" required
                ><option value="">Bitte auswählen</option>
                <option v-for="person in staff" :key="person.id" :value="person.id">
                  {{ person.name }}
                </option></Select
              ></label
            >
            <label class="grid gap-1 font-medium"
              >Frist ({{ report.time_zone }})<Input v-model="draft.deadline" required type="datetime-local"
            /></label>
            <label class="grid gap-1 font-medium"
              >Begründung<Textarea v-model="draft.reason" required maxlength="1000"
            /></label>
            <Alert v-if="warning" tone="destructive" role="alert">{{ warning }}</Alert>
            <div class="flex flex-wrap gap-2">
              <Button
                type="submit"
                shape="pill"
                :disabled="busy || !draft.assignee || draft.reason.trim().length < 3"
                >Aufgabe erstellen</Button
              ><Button :disabled="busy" variant="ghost" shape="pill" @click="selected = undefined"
                >Abbrechen</Button
              >
            </div>
          </form>
        </div>
      </template>
      <Disclosure v-if="report.capacity" label="Freie Kapazität und Abwesenheiten">
        <div class="grid gap-3 pt-2">
          <div v-if="report.capacity.weeks.length" class="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
            <div
              v-for="item in report.capacity.weeks"
              :key="item.week"
              class="grid gap-0.5 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 tabular-nums"
            >
              <span class="text-xs font-medium text-muted-foreground">Woche ab {{ item.week }}</span>
              <strong class="font-display text-base font-semibold">
                {{ formatMinutes(item.free_minutes) }} frei
              </strong>
              <span class="text-xs text-muted-foreground">
                {{ numberFormat.format(item.people) }} Personen
              </span>
            </div>
          </div>
          <p v-for="row in report.capacity.absences" :key="row.id" class="text-muted-foreground tabular-nums">
            {{ row.name }} · {{ dateTime(row.starts_at, 'de', report.time_zone) }} –
            {{ dateTime(row.ends_at, 'de', report.time_zone) }}
          </p>
        </div>
      </Disclosure>
      <Disclosure v-if="report.receivables" label="Forderungen">
        <div class="grid gap-3 pt-2">
          <div v-if="report.receivables.currencies.length" class="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
            <div
              v-for="row in report.receivables.currencies"
              :key="row.currency"
              class="grid gap-1 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 tabular-nums"
            >
              <strong class="font-display text-base font-semibold">{{ row.currency }}</strong>
              <span class="text-xs text-muted-foreground">
                Berechnet: {{ money(row.invoiced, row.currency) }} · Bezahlt:
                {{ money(row.received, row.currency) }}
              </span>
              <span class="text-sm font-medium"> Offen: {{ money(row.outstanding, row.currency) }} </span>
            </div>
          </div>
          <p
            v-for="row in report.receivables.overdue"
            :key="row.id"
            class="text-muted-foreground tabular-nums"
          >
            {{ row.number }} · {{ row.organisation }} · fällig {{ row.due_on }} ·
            {{ money(row.outstanding_total, row.currency) }}
          </p>
        </div>
      </Disclosure>
    </template>
  </component>
</template>
