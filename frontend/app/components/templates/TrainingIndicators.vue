<script setup lang="ts">
import { UCard } from '#components'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import type { AdminContext } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { money } from '~/lib/finance'
import { getNumberFormatter } from '~/lib/format-cache'
import { invalidateDomainQueries } from '~/lib/query-client'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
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
import { abortSignalAny } from '~/lib/abort-signal'
const props = withDefaults(
  defineProps<{ ctx: AdminContext; period: Period; embedded?: boolean; refreshTick?: number }>(),
  { embedded: false, refreshTick: 0 },
)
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
  actionError = ref(''),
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
const wrapperAttrs = computed<Record<string, unknown>>(() =>
  props.embedded
    ? { class: 'grid gap-4 text-sm' }
    : { class: portalCardClass({ accent: 'lilac' }), ui: { body: 'grid gap-4 p-5 text-sm' } },
)
const organisationItems = computed(() => [
  selectItem('Alle Unternehmen', ''),
  ...(report.value?.filters.organisations ?? []).map((row) => selectItem(row.name, row.id)),
])
const topicItems = computed(() => [
  selectItem('Alle Themen', ''),
  ...(report.value?.filters.topics ?? []).map((row) => selectItem(row.label_de || row.label_en, row.id)),
])
const issueStatusItems = [
  selectItem('Alle Hinweise', 'all'),
  selectItem('Nicht bestätigt', 'unacknowledged'),
  selectItem('Bestätigt', 'acknowledged'),
  selectItem('Eskalation: Offen', 'open'),
  selectItem('Eskalation: In Bearbeitung', 'doing'),
  selectItem('Eskalation: Erledigt', 'done'),
]
const assigneeItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...staff.value.map((person) => selectItem(person.name, person.id)),
])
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
  if (change && busy.value) return
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  const ctx = { ...props.ctx, signal: abortSignalAny([controller.signal, props.ctx.signal]) }
  busy.value = true
  error.value = false
  actionError.value = ''
  warning.value = ''
  let changed = false
  try {
    if (change) {
      await change(ctx)
      changed = true
      invalidateDomainQueries('course-', 'dashboard')
      if (ctx.signal.aborted) return
      selected.value = undefined
    }
    report.value = await trainingReport(ctx, props.period, filters.value)
  } catch (e) {
    if (ctx.signal.aborted) return
    if (e instanceof Error && e.message === 'deadline') {
      warning.value =
        'Zuständigkeit und Frist prüfen. Die Frist muss in der Zukunft und spätestens am Kursstart liegen.'
    } else if (changed && report.value) {
      actionError.value = 'Änderung gespeichert, Aktualisierung fehlgeschlagen. Bitte neu laden.'
    } else if (report.value) {
      actionError.value = 'Aktualisierung fehlgeschlagen. Der zuletzt geladene Stand bleibt sichtbar.'
    } else {
      error.value = true
    }
  } finally {
    if (activeController === controller) busy.value = false
  }
}
async function start(issue: TrainingIssue) {
  if (busy.value) return
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  const ctx = { ...props.ctx, signal: abortSignalAny([controller.signal, props.ctx.signal]) }
  busy.value = true
  actionError.value = ''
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
    if (!ctx.signal.aborted) {
      actionError.value = 'Zuständige Personen konnten nicht geladen werden. Bitte erneut versuchen.'
    }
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
  [() => props.period.from, () => props.period.until, () => props.refreshTick],
  () => {
    void load()
  },
  { immediate: true },
)
</script>
<template>
  <component :is="embedded ? 'div' : UCard" v-bind="wrapperAttrs">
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
    <AsyncState v-if="error && !report" state="unavailable" @retry="load()" />
    <AsyncState v-else-if="!report" state="loading" />
    <template v-else>
      <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :description="actionError">
        <template #actions>
          <UButton color="neutral" variant="outline" size="sm" :disabled="busy" @click="load()">
            Erneut laden
          </UButton>
        </template>
      </UAlert>
      <div class="grid gap-3 md:grid-cols-2">
        <label class="grid gap-1 font-medium"
          >Unternehmen<USelect
            :model-value="toSelectValue(filters.organisation)"
            :items="organisationItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            class="w-full"
            @update:model-value="
              filters.organisation = fromSelectValue($event);
              load()
            "
        /></label>
        <label class="grid gap-1 font-medium"
          >Thema<USelect
            :model-value="toSelectValue(filters.topic)"
            :items="topicItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            class="w-full"
            @update:model-value="
              filters.topic = fromSelectValue($event);
              load()
            "
        /></label>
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
          <USelect
            :model-value="issueStatus"
            :items="issueStatusItems"
            value-key="value"
            label-key="label"
            aria-label="Hinweisstatus filtern"
            @update:model-value="
              issueStatus = String($event ?? 'all') as
                | 'all'
                | 'acknowledged'
                | 'unacknowledged'
                | 'open'
                | 'doing'
                | 'done'
            "
          />
        </div>
        <UCheckbox
          :model-value="show"
          label="Bestätigte Hinweise anzeigen"
          @update:model-value="show = $event === true"
        />
        <p v-if="!issues.length" class="text-xs text-muted">Keine Hinweise für die aktuelle Filterung.</p>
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
            <UBadge color="neutral" variant="subtle">{{ labels[issue.code] }}</UBadge>
            <UBadge v-if="issue.acknowledged" color="success" variant="subtle">Bestätigt</UBadge>
            <UBadge
              v-if="issue.escalation"
              :color="issue.escalation.state === 'done' ? 'success' : 'warning'"
              variant="subtle"
            >
              {{ states[issue.escalation.state] }}
            </UBadge>
          </div>
          <p class="text-muted tabular-nums">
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
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="load((ctx) => acknowledge(ctx, issue))"
              >{{ issue.acknowledged ? 'Bestätigung zurücknehmen' : 'Hinweis bestätigen' }}</UButton
            >
            <UButton
              v-if="!issue.escalation"
              type="button"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy || Date.parse(issue.starts_at) <= Date.now()"
              @click="start(issue)"
              >Eskalieren</UButton
            >
          </div>
          <form v-if="selected === issue" class="grid gap-2" @submit.prevent="submit">
            <label class="grid gap-1 font-medium"
              >Zuständig<USelect
                :model-value="toSelectValue(draft.assignee)"
                :items="assigneeItems"
                value-key="value"
                label-key="label"
                required
                class="w-full"
                @update:model-value="draft.assignee = fromSelectValue($event)"
            /></label>
            <label class="grid gap-1 font-medium"
              >Frist ({{ report.time_zone }})<UInput
                :model-value="draft.deadline"
                required
                type="datetime-local"
                class="w-full"
                @update:model-value="draft.deadline = String($event ?? '')"
            /></label>
            <label class="grid gap-1 font-medium"
              >Begründung<UTextarea
                :model-value="draft.reason"
                required
                maxlength="1000"
                class="w-full"
                @update:model-value="draft.reason = String($event ?? '')"
            /></label>
            <UAlert v-if="warning" color="error" variant="subtle" role="alert" :title="warning" />
            <div class="flex flex-wrap gap-2">
              <UButton
                type="submit"
                color="primary"
                variant="solid"
                class="rounded-full"
                :disabled="busy || !draft.assignee || draft.reason.trim().length < 3"
                >Aufgabe erstellen</UButton
              ><UButton
                type="button"
                :disabled="busy"
                color="neutral"
                variant="ghost"
                class="rounded-full"
                @click="selected = undefined"
                >Abbrechen</UButton
              >
            </div>
          </form>
        </div>
      </template>
      <PortalDisclosure v-if="report.capacity" label="Freie Kapazität und Abwesenheiten">
        <div class="grid gap-3 pt-2">
          <div v-if="report.capacity.weeks.length" class="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
            <div
              v-for="item in report.capacity.weeks"
              :key="item.week"
              class="grid gap-0.5 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 tabular-nums"
            >
              <span class="text-xs font-medium text-muted">Woche ab {{ item.week }}</span>
              <strong class="font-display text-base font-semibold">
                {{ formatMinutes(item.free_minutes) }} frei
              </strong>
              <span class="text-xs text-muted"> {{ numberFormat.format(item.people) }} Personen </span>
            </div>
          </div>
          <p v-for="row in report.capacity.absences" :key="row.id" class="text-muted tabular-nums">
            {{ row.name }} · {{ dateTime(row.starts_at, 'de', report.time_zone) }} –
            {{ dateTime(row.ends_at, 'de', report.time_zone) }}
          </p>
        </div>
      </PortalDisclosure>
      <PortalDisclosure v-if="report.receivables" label="Forderungen">
        <div class="grid gap-3 pt-2">
          <div v-if="report.receivables.currencies.length" class="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
            <div
              v-for="row in report.receivables.currencies"
              :key="row.currency"
              class="grid gap-1 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 tabular-nums"
            >
              <strong class="font-display text-base font-semibold">{{ row.currency }}</strong>
              <span class="text-xs text-muted">
                Berechnet: {{ money(row.invoiced, row.currency) }} · Bezahlt:
                {{ money(row.received, row.currency) }}
              </span>
              <span class="text-sm font-medium"> Offen: {{ money(row.outstanding, row.currency) }} </span>
            </div>
          </div>
          <p v-for="row in report.receivables.overdue" :key="row.id" class="text-muted tabular-nums">
            {{ row.number }} · {{ row.organisation }} · fällig {{ row.due_on }} ·
            {{ money(row.outstanding_total, row.currency) }}
          </p>
        </div>
      </PortalDisclosure>
    </template>
  </component>
</template>
