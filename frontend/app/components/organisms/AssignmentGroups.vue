<script setup lang="ts">
import { computed, ref } from 'vue'
import { DateTime } from 'luxon'
import {
  assignmentTeamInput,
  type CourseAssignmentTeam,
} from '../../../shared/courses/course-assignment-schema'
import { zonedInstantForScheduleEdit } from '../../../shared/courses/dates'
import type { Task, Change } from '~/lib/course-assignments'
import type { CourseWorkspace } from '~/lib/course-workspace'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Button from '~/components/ui/Button.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
const props = defineProps<{
  task: Task
  zone: string
  roster: NonNullable<CourseWorkspace['roster']>
  staff: boolean
  disabled: boolean
}>()
const emit = defineEmits<{ change: [item: Change] }>()
const editing = ref('')
const title = ref('')
const members = ref<string[]>([])
const due = ref('')
const attempts = ref('')
const error = ref('')
const target = ref('')
const extension = ref('')
const people = computed(() => props.roster.filter((p) => p.status === 'enrolled'))
const current = computed(() => props.task.teams.find((t) => t.id === editing.value))
const local = (instant?: string | null) =>
  instant ? DateTime.fromISO(instant, { zone: props.zone }).toFormat("yyyy-MM-dd'T'HH:mm") : ''
function edit(row?: CourseAssignmentTeam) {
  editing.value = row?.id ?? crypto.randomUUID()
  title.value = row?.title ?? ''
  members.value = [...(row?.member_ids ?? [])]
  due.value = local(row?.due_at)
  attempts.value = row?.max_attempts == null ? '' : String(row.max_attempts)
  error.value = ''
}
function member(id: string, on: boolean) {
  members.value = on ? [...new Set([...members.value, id])] : members.value.filter((x) => x !== id)
}
function removeGroup(id: string) {
  editing.value = ''
  emit('change', { action: 'remove_team', id })
}
function save() {
  try {
    const prior = current.value
    const payload = assignmentTeamInput.parse({
      team_id: editing.value,
      title: title.value,
      member_ids: members.value,
      due_at: due.value
        ? zonedInstantForScheduleEdit(due.value, props.zone, prior?.due_at ?? undefined, props.zone)
        : null,
      max_attempts: attempts.value ? Number(attempts.value) : null,
      rubric: prior?.rubric ?? null,
    })
    if (payload.member_ids.some((id) => !people.value.some((p) => p.user_id === id)))
      throw new Error('member')
    emit('change', { action: 'save_team', payload })
    editing.value = ''
  } catch {
    error.value = 'Bitte Namen, Teilnehmende, Frist und Versuchszahl prüfen.'
  }
}
function extend() {
  try {
    const previous = props.task.extensions.find((e) => e.user_id === target.value)
    const date = zonedInstantForScheduleEdit(
      extension.value,
      props.zone,
      previous?.due_at ?? undefined,
      props.zone,
    )
    if (!date || !people.value.some((p) => p.user_id === target.value)) throw new Error('date')
    emit('change', { action: 'extend', user: target.value, date })
    target.value = extension.value = error.value = ''
  } catch {
    error.value = 'Bitte Person und neue Frist prüfen.'
  }
}
</script>
<template>
  <details class="rounded-lg border p-3">
    <summary class="cursor-pointer font-semibold">Gruppen und individuelle Fristen</summary>
    <div class="mt-3 grid gap-3">
      <template v-if="staff">
        <article v-for="group in task.teams" :key="group.id" class="grid gap-2 rounded-lg border p-3">
          <strong>{{ group.title }}</strong>
          <p class="text-muted-foreground">
            {{ group.member_ids.map((id) => roster.find((p) => p.user_id === id)?.name ?? id).join(', ') }}
          </p>
          <p v-if="group.locked" class="text-muted-foreground">Gruppe hat bereits eine Abgabe.</p>
          <div v-else class="flex flex-wrap gap-2">
            <Button size="sm" variant="outline" :disabled="disabled" @click="edit(group)">Bearbeiten</Button>
            <Button
              size="sm"
              variant="ghost"
              :disabled="disabled"
              @click="removeGroup(group.id)"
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
        <form v-else class="grid gap-3 rounded-lg border p-3" @submit.prevent="save">
          <FieldLabel label="Gruppenname"><Input v-model="title" maxlength="100" required /></FieldLabel>
          <FieldLabel label="Abgabefrist in der Kurszeitzone"
            ><Input v-model="due" type="datetime-local"
          /></FieldLabel>
          <FieldLabel label="Versuche"
            ><Input v-model="attempts" type="number" min="1" max="10"
          /></FieldLabel>
          <fieldset class="grid gap-1">
            <legend class="text-sm font-medium">Mitglieder</legend>
            <Checkbox
              v-for="person in people"
              :key="person.user_id"
              :model-value="members.includes(person.user_id)"
              :disabled="disabled"
              @update:model-value="member(person.user_id, $event)"
              >{{ person.name }}</Checkbox
            >
          </fieldset>
          <div class="flex flex-wrap gap-2">
            <Button type="submit" :disabled="disabled">Gruppe speichern</Button>
            <Button variant="outline" :disabled="disabled" @click="editing = ''">Abbrechen</Button>
          </div>
        </form>
      </template>
      <form class="grid gap-3" @submit.prevent="extend">
        <FieldLabel label="Teilnehmende Person">
          <Select v-model="target" required
            ><option value="">Person auswählen</option>
            <option v-for="person in people" :key="person.user_id" :value="person.user_id">
              {{ person.name }}
            </option></Select
          >
        </FieldLabel>
        <FieldLabel label="Neue Frist"
          ><Input v-model="extension" type="datetime-local" required
        /></FieldLabel>
        <Button type="submit" class="justify-self-start" :disabled="disabled || !target"
          >Frist verlängern</Button
        >
      </form>
      <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
    </div>
  </details>
</template>
