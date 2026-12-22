<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, ref, shallowRef, onScopeDispose } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import type { AdminContext } from '~/lib/admin'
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
import AsyncState from '~/components/molecules/AsyncState.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Input from '~/components/ui/Input.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
const props = defineProps<{ ctx: AdminContext; period: Period }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
const report = shallowRef<Training>(),
  staff = shallowRef<Staff>([])
const filters = ref({ organisation: '', topic: '' })
const draft = ref({ assignee: ctx.session.user.id, reason: '', deadline: '' })
const busy = ref(false),
  error = ref(false),
  warning = ref(''),
  show = ref(false),
  selected = shallowRef<TrainingIssue>()
const labels = {
  staffing: 'Besetzung',
  delivery: 'Durchführung',
  agreement: 'Vertrag',
  qualification: 'Qualifikation',
  preparation: 'Vorbereitung',
}
const states = { open: 'Offen', doing: 'In Bearbeitung', done: 'Erledigt' }
const issues = computed(
  () =>
    report.value?.operations?.issues.filter(
      (i) => show.value || !i.acknowledged || (i.escalation && i.escalation.state !== 'done'),
    ) ?? [],
)
async function load(change?: () => Promise<unknown>) {
  if (busy.value) return
  busy.value = true
  error.value = false
  warning.value = ''
  try {
    if (change) await change()
    selected.value = undefined
    report.value = await trainingReport(ctx, props.period, filters.value)
  } catch (e) {
    if (e instanceof Error && e.message === 'deadline')
      warning.value =
        'Zuständigkeit und Frist prüfen. Die Frist muss in der Zukunft und spätestens am Kursstart liegen.'
    else error.value = true
  } finally {
    busy.value = false
  }
}
async function start(issue: TrainingIssue) {
  busy.value = true
  try {
    staff.value = await assignees(ctx)
    selected.value = issue
    draft.value = {
      assignee: staff.value.some((row) => row.id === ctx.session.user.id) ? ctx.session.user.id : '',
      reason: '',
      deadline: '',
    }
    warning.value = ''
  } catch {
    error.value = true
  } finally {
    busy.value = false
  }
}
function submit() {
  const row = selected.value,
    data = report.value
  if (!row || !data) return
  void load(() => escalate(ctx, row, props.period, filters.value, data.time_zone, staff.value, draft.value))
}
void load()
</script>
<template>
  <Card accent="lilac" class="grid gap-4 rounded-2xl p-4 text-sm">
    <h2 class="font-display font-semibold">Trainingssteuerung</h2>
    <AsyncState v-if="error" state="unavailable" @retry="load()" />
    <AsyncState v-else-if="!report" state="loading" />
    <template v-else>
      <div class="grid gap-3 md:grid-cols-2">
        <label
          >Unternehmen<Select v-model="filters.organisation" :disabled="busy" @change="load()"
            ><option value="">Alle Unternehmen</option>
            <option v-for="row in report.filters.organisations" :key="row.id" :value="row.id">
              {{ row.name }}
            </option></Select
          ></label
        >
        <label
          >Thema<Select v-model="filters.topic" :disabled="busy" @change="load()"
            ><option value="">Alle Themen</option>
            <option v-for="row in report.filters.topics" :key="row.id" :value="row.id">
              {{ row.label_de || row.label_en }}
            </option></Select
          ></label
        >
      </div>
      <template v-if="report.operations">
        <p>
          {{ report.operations.upcoming }} geplant · {{ report.operations.active }} aktiv ·
          {{ report.operations.unstaffed }} unbesetzt · {{ report.operations.partly_staffed }} teilweise
          besetzt · {{ report.operations.attention }} mit Handlungsbedarf
        </p>
        <p>
          {{ report.operations.assigned_minutes }} Minuten zugewiesen ·
          {{ report.operations.unassigned_minutes }} Minuten offen
        </p>
        <Checkbox v-model="show">Bestätigte Hinweise anzeigen</Checkbox>
        <div
          v-for="issue in issues"
          :key="issue.run_id + issue.code"
          class="grid gap-2 border-t border-hairline/80 pt-3"
        >
          <NuxtLink
            class="font-medium underline"
            :to="issue.code === 'staffing' ? '/courses?run=' + issue.run_id : '/readiness/' + issue.run_id"
            >{{ issue.title }}</NuxtLink
          >
          <p>{{ labels[issue.code] }} · {{ dateTime(issue.starts_at, 'de', report.time_zone) }}</p>
          <NuxtLink
            v-if="issue.escalation"
            :to="{ path: '/workbench', query: { escalation: issue.escalation.id } }"
            class="underline"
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
              @click="load(() => acknowledge(ctx, issue))"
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
            <label
              >Zuständig<Select v-model="draft.assignee" required
                ><option value="">Bitte auswählen</option>
                <option v-for="person in staff" :key="person.id" :value="person.id">
                  {{ person.name }}
                </option></Select
              ></label
            >
            <label
              >Frist ({{ report.time_zone }})<Input v-model="draft.deadline" required type="datetime-local"
            /></label>
            <label>Begründung<Textarea v-model="draft.reason" required maxlength="1000" /></label>
            <p v-if="warning" role="alert">{{ warning }}</p>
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
        <p v-for="item in report.capacity.weeks" :key="item.week">
          {{ item.week }} · {{ item.people }} Personen · {{ item.free_minutes }} Min.
        </p>
        <p v-for="row in report.capacity.absences" :key="row.id">
          {{ row.name }} · {{ dateTime(row.starts_at, 'de', report.time_zone) }} –
          {{ dateTime(row.ends_at, 'de', report.time_zone) }}
        </p>
      </Disclosure>
      <Disclosure v-if="report.receivables" label="Forderungen">
        <p v-for="row in report.receivables.currencies" :key="row.currency">
          {{ row.currency }} · {{ row.invoiced }} berechnet · {{ row.received }} bezahlt ·
          {{ row.outstanding }} offen
        </p>
        <p v-for="row in report.receivables.overdue" :key="row.id">
          {{ row.number }} · {{ row.organisation }} · fällig {{ row.due_on }} · {{ row.outstanding_total }}
          {{ row.currency }}
        </p>
      </Disclosure></template
    ></Card
  >
</template>
