<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { DateTime } from 'luxon'
import {
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from 'reka-ui'
import {
  assignmentTeamInput,
  rubricIsOrdered,
  type CourseAssignmentTeam,
} from '../../../shared/courses/course-assignment-schema'
import { zonedInstantForScheduleEdit } from '../../../shared/courses/dates'
import type { Task, Change } from '~/lib/course-assignments'
import type { CourseWorkspace } from '~/lib/course-workspace'
import { courseTime } from '~/lib/course-library'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Button from '~/components/ui/Button.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import AssignmentRubric from '~/components/molecules/AssignmentRubric.vue'

const props = defineProps<{
  task: Task
  zone: string
  roster: NonNullable<CourseWorkspace['roster']>
  staff: boolean
  disabled: boolean
  actor?: string
}>()
const emit = defineEmits<{ change: [item: Change] }>()

const editing = ref('')
const title = ref('')
const members = ref<string[]>([])
const due = ref('')
const attempts = ref('')
const customRubric = ref(false)
const rubric = ref<Task['rubric']>([])
const confirmRemove = ref<CourseAssignmentTeam | null>(null)
const error = ref('')
const target = ref('')
const extension = ref('')

const people = computed(() =>
  props.roster.filter((p) => p.status === 'enrolled' && p.user_id !== props.actor),
)
const memberChoices = computed(() =>
  props.roster.filter((p) => p.status === 'enrolled' || members.value.includes(p.user_id)),
)
const current = computed(() => props.task.teams.find((t) => t.id === editing.value))
const selectedExtension = computed(() => props.task.extensions.find((e) => e.user_id === target.value))

const local = (instant?: string | null) =>
  instant ? DateTime.fromISO(instant, { zone: props.zone }).toFormat("yyyy-MM-dd'T'HH:mm") : ''

const personName = (userId: string) => props.roster.find((p) => p.user_id === userId)?.name ?? userId

watch(
  () => props.task.assignment_id,
  () => {
    editing.value = ''
    confirmRemove.value = null
    target.value = ''
    extension.value = ''
    error.value = ''
  },
)

watch(
  [target, () => props.task.extensions, () => props.zone],
  ([userId]) => {
    const existing = props.task.extensions.find((e) => e.user_id === userId)
    extension.value = existing ? local(existing.due_at) : ''
  },
)

function edit(row?: CourseAssignmentTeam) {
  editing.value = row?.id ?? crypto.randomUUID()
  title.value = row?.title ?? ''
  members.value = [...(row?.member_ids ?? [])]
  due.value = local(row?.due_at)
  attempts.value = row?.max_attempts == null ? '' : String(row.max_attempts)
  customRubric.value = row?.rubric != null
  rubric.value = row?.rubric ? structuredClone(row.rubric) : structuredClone(props.task.rubric)
  error.value = ''
}

function toggleCustomRubric(enabled: boolean) {
  customRubric.value = enabled
  if (enabled && !rubric.value.length) rubric.value = structuredClone(props.task.rubric)
}

function member(id: string, on: boolean) {
  if (current.value?.locked) return
  members.value = on ? [...new Set([...members.value, id])] : members.value.filter((x) => x !== id)
}

function confirmRemoveGroup() {
  const row = confirmRemove.value
  if (!row || row.locked || props.disabled) return
  confirmRemove.value = null
  if (editing.value === row.id) editing.value = ''
  emit('change', { action: 'remove_team', id: row.id })
}

function save() {
  try {
    const prior = current.value
    const nextRubric = customRubric.value ? structuredClone(rubric.value) : null
    if (nextRubric && !rubricIsOrdered(nextRubric)) throw new Error('rubric')
    const nextDue = due.value
      ? zonedInstantForScheduleEdit(due.value, props.zone, prior?.due_at ?? undefined, props.zone)
      : null
    if (due.value && !nextDue) throw new Error('due')
    const payload = assignmentTeamInput.parse({
      team_id: editing.value,
      title: title.value,
      member_ids: members.value,
      due_at: nextDue,
      max_attempts: attempts.value ? Number(attempts.value) : null,
      rubric: nextRubric,
    })
    const unchangedMembers =
      prior !== undefined &&
      payload.member_ids.length === prior.member_ids.length &&
      [...payload.member_ids].sort().every((id, idx) => id === [...prior.member_ids].sort()[idx])
    if (prior?.locked && !unchangedMembers) throw new Error('locked')
    if (
      !unchangedMembers &&
      payload.member_ids.some((id) => !props.roster.some((p) => p.user_id === id && p.status === 'enrolled'))
    )
      throw new Error('member')
    emit('change', { action: 'save_team', payload })
    editing.value = ''
    error.value = ''
  } catch {
    error.value =
      'Bitte Namen, Teilnehmende, Frist, Versuchszahl und optionales Bewertungsraster prüfen.'
  }
}

function extend() {
  try {
    if (!props.task.published_version) throw new Error('unpublished')
    const previous = selectedExtension.value
    const date = zonedInstantForScheduleEdit(
      extension.value,
      props.zone,
      previous?.due_at ?? undefined,
      props.zone,
    )
    if (!date || !people.value.some((p) => p.user_id === target.value)) throw new Error('date')
    if (Date.parse(date) <= Math.max(Date.now(), Date.parse(previous?.due_at ?? props.task.due_at)))
      throw new Error('deadline')
    emit('change', { action: 'extend', user: target.value, date })
    error.value = ''
  } catch {
    error.value = 'Bitte Person und eine spätere, eindeutige Frist in der Kurszeitzone prüfen.'
  }
}
</script>
<template>
  <details class="rounded-lg border p-3">
    <summary class="cursor-pointer font-semibold">
      {{ staff ? 'Gruppen und individuelle Fristen' : 'Individuelle Fristen' }}
    </summary>
    <div class="mt-3 grid gap-4">
      <template v-if="staff">
        <article v-for="group in task.teams" :key="group.id" class="grid gap-2 rounded-lg border p-3">
          <strong>{{ group.title }}</strong>
          <p class="text-muted-foreground">
            {{ group.member_ids.map(personName).join(', ') }}
          </p>
          <p v-if="group.due_at" class="text-xs text-muted-foreground">
            Teamfrist: {{ courseTime(group.due_at, zone) }}
          </p>
          <p v-if="group.max_attempts != null" class="text-xs text-muted-foreground">
            Versuche: {{ group.max_attempts }}
          </p>
          <p v-if="group.rubric" class="text-xs text-muted-foreground">
            Eigenes Bewertungsraster hinterlegt.
          </p>
          <p v-if="group.locked" class="text-xs text-muted-foreground">
            Mitglieder sind nach der ersten Abgabe gesperrt. Titel, Frist, Versuche und Bewertungsraster
            bleiben anpassbar.
          </p>
          <div class="flex flex-wrap gap-2">
            <Button size="sm" variant="outline" :disabled="disabled" @click="edit(group)">Bearbeiten</Button>
            <Button
              v-if="!group.locked"
              size="sm"
              variant="ghost"
              :disabled="disabled"
              @click="confirmRemove = group"
              >Gruppe entfernen</Button
            >
          </div>
        </article>
        <Button
          v-if="!editing"
          size="sm"
          variant="outline"
          class="justify-self-start"
          :disabled="disabled"
          @click="edit()"
          >Gruppe anlegen</Button
        >
        <form v-else class="grid min-w-0 gap-3 rounded-lg border p-3" @submit.prevent="save">
          <FieldLabel label="Gruppenname"><Input v-model="title" maxlength="100" required /></FieldLabel>
          <FieldLabel :label="`Abgabefrist in ${zone} (optional)`"
            ><Input v-model="due" type="datetime-local"
          /></FieldLabel>
          <FieldLabel label="Versuche (optional)"
            ><Input v-model="attempts" type="number" min="1" max="10"
          /></FieldLabel>
          <div class="grid gap-2">
            <Checkbox
              :model-value="customRubric"
              :disabled="disabled"
              @update:model-value="toggleCustomRubric"
              >Eigenes Bewertungsraster für diese Gruppe verwenden</Checkbox
            >
            <AssignmentRubric v-if="customRubric" v-model="rubric" />
          </div>
          <fieldset class="grid gap-1" :disabled="disabled || !!current?.locked">
            <legend class="text-sm font-medium">Mitglieder</legend>
            <p v-if="current?.locked" class="text-xs text-muted-foreground">
              Die Mitglieder stehen seit der ersten Teamabgabe fest.
            </p>
            <p v-if="!memberChoices.length" class="text-xs text-muted-foreground">
              Keine eingeschriebenen Teilnehmenden verfügbar.
            </p>
            <Checkbox
              v-for="person in memberChoices"
              :key="person.user_id"
              :model-value="members.includes(person.user_id)"
              :disabled="disabled || !!current?.locked"
              @update:model-value="member(person.user_id, $event)"
              >{{ person.name }}</Checkbox
            >
          </fieldset>
          <div class="flex flex-wrap gap-2">
            <Button type="submit" :disabled="disabled">Gruppe speichern</Button>
            <Button
              v-if="current && !current.locked"
              variant="destructive"
              :disabled="disabled"
              @click="confirmRemove = current"
              >Gruppe entfernen</Button
            >
            <Button variant="outline" :disabled="disabled" @click="editing = ''">Abbrechen</Button>
          </div>
        </form>
      </template>

      <section v-if="task.published_version" class="grid gap-3 border-t pt-3">
        <h4 class="font-semibold">Fristverlängerungen</h4>
        <ul v-if="task.extensions.length" class="grid gap-1 text-xs text-muted-foreground">
          <li v-for="item in task.extensions" :key="item.user_id">
            {{ personName(item.user_id) }} · {{ courseTime(item.due_at, zone) }}
          </li>
        </ul>
        <form class="grid gap-3" @submit.prevent="extend">
          <FieldLabel label="Teilnehmende Person">
            <Select v-model="target" :disabled="disabled" required>
              <option value="">Person auswählen</option>
              <option v-for="person in people" :key="person.user_id" :value="person.user_id">
                {{ person.name }}
              </option>
            </Select>
          </FieldLabel>
          <p v-if="selectedExtension" class="text-xs text-muted-foreground">
            Aktuelle Verlängerung: {{ courseTime(selectedExtension.due_at, zone) }}
          </p>
          <FieldLabel :label="`Neue Frist (${zone})`">
            <Input v-model="extension" type="datetime-local" :disabled="disabled" required />
          </FieldLabel>
          <Button type="submit" class="justify-self-start" :disabled="disabled || !target"
            >Frist verlängern</Button
          >
        </form>
      </section>
      <p v-else class="text-xs text-muted-foreground">
        Individuelle Fristverlängerungen sind erst nach dem Veröffentlichen möglich.
      </p>

      <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
    </div>
  </details>

  <DialogRoot
    :open="confirmRemove !== null"
    @update:open="
      (open) => {
        if (!open) confirmRemove = null
      }
    "
  >
    <DialogPortal>
      <DialogOverlay class="fixed inset-0 z-50 bg-foreground/30 backdrop-blur-xs" />
      <DialogContent
        class="fixed top-1/2 left-1/2 z-50 grid w-[min(26rem,calc(100%-2rem))] -translate-x-1/2 -translate-y-1/2 gap-4 rounded-xl border bg-card p-5 text-foreground shadow-xl focus:outline-none"
      >
        <DialogTitle class="text-base font-semibold">Gruppe entfernen</DialogTitle>
        <DialogDescription class="text-sm text-muted-foreground">
          Möchtest du die Gruppe „{{ confirmRemove?.title }}“ wirklich entfernen?
        </DialogDescription>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" :disabled="disabled" @click="confirmRemove = null">Abbrechen</Button>
          <Button variant="destructive" :disabled="disabled" @click="confirmRemoveGroup"
            >Entfernen bestätigen</Button
          >
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
