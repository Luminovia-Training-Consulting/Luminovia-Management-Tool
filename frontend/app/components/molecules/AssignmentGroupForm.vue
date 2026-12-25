<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import {
  assignmentTeamInput,
  rubricIsOrdered,
  type CourseAssignmentTeam,
} from '../../../shared/courses/course-assignment-schema'
import { zonedInstantForScheduleEdit } from '../../../shared/courses/dates'
import { localDatetimeInput, type Task, type Change } from '~/lib/course-assignments'
import type { CourseWorkspace } from '~/lib/course-workspace'
import AssignmentRubric from '~/components/molecules/AssignmentRubric.vue'

type SaveTeamPayload = Extract<Change, { action: 'save_team' }>['payload']

const props = defineProps<{
  teamId: string
  current?: CourseAssignmentTeam
  defaultRubric: Task['rubric']
  zone: string
  roster: NonNullable<CourseWorkspace['roster']>
  disabled: boolean
}>()

const emit = defineEmits<{
  save: [payload: SaveTeamPayload]
  remove: [group: CourseAssignmentTeam]
  cancel: []
  error: [message: string]
}>()

const title = ref('')
const members = shallowRef<string[]>([])
const due = ref('')
const attempts = ref('')
const customRubric = ref(false)
const rubric = ref<Task['rubric']>([])

const local = (instant?: string | null) => (instant ? localDatetimeInput(instant, props.zone) : '')

const memberChoices = computed(() =>
  props.roster.filter((p) => p.status === 'enrolled' || members.value.includes(p.user_id)),
)

watch(
  () => props.teamId,
  () => {
    const row = props.current
    title.value = row?.title ?? ''
    members.value = [...(row?.member_ids ?? [])]
    due.value = local(row?.due_at)
    attempts.value = row?.max_attempts == null ? '' : String(row.max_attempts)
    customRubric.value = row?.rubric != null
    rubric.value = row?.rubric ? structuredClone(row.rubric) : structuredClone(props.defaultRubric)
  },
  { immediate: true },
)

function toggleCustomRubric(enabled: boolean) {
  customRubric.value = enabled
  if (enabled && !rubric.value.length) rubric.value = structuredClone(props.defaultRubric)
}

function toggleMember(id: string, on: boolean) {
  if (props.current?.locked) return
  members.value = on ? [...new Set([...members.value, id])] : members.value.filter((x) => x !== id)
}

function submit() {
  try {
    const prior = props.current
    const nextRubric = customRubric.value ? structuredClone(rubric.value) : null
    if (nextRubric && !rubricIsOrdered(nextRubric)) throw new Error('rubric')
    const nextDue = due.value
      ? zonedInstantForScheduleEdit(due.value, props.zone, prior?.due_at ?? undefined, props.zone)
      : null
    if (due.value && !nextDue) throw new Error('due')
    const payload = assignmentTeamInput.parse({
      team_id: props.teamId,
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
    emit('save', payload)
  } catch {
    emit('error', 'Bitte Namen, Teilnehmende, Frist, Versuchszahl und optionales Bewertungsraster prüfen.')
  }
}
</script>

<template>
  <UForm
    :state="{ title, due, attempts }"
    :loading-auto="false"
    class="grid min-w-0 gap-3 rounded-lg border p-3"
    @submit="submit"
  >
    <UFormField label="Gruppenname" required>
      <UInput v-model="title" maxlength="100" required class="w-full" />
    </UFormField>
    <UFormField :label="`Abgabefrist in ${zone} (optional)`">
      <UInput v-model="due" type="datetime-local" class="w-full" />
    </UFormField>
    <UFormField label="Versuche (optional)">
      <UInput
        :model-value="attempts"
        type="number"
        min="1"
        max="10"
        class="w-full"
        @update:model-value="attempts = String($event ?? '')"
      />
    </UFormField>
    <div class="grid gap-2">
      <UCheckbox
        :model-value="customRubric"
        :disabled="disabled"
        label="Eigenes Bewertungsraster für diese Gruppe verwenden"
        @update:model-value="toggleCustomRubric($event === true)"
      />
      <AssignmentRubric v-if="customRubric" v-model="rubric" />
    </div>
    <fieldset class="grid gap-1" :disabled="disabled || !!current?.locked">
      <legend class="text-sm font-medium">Mitglieder</legend>
      <p v-if="current?.locked" class="text-xs text-muted">
        Die Mitglieder stehen seit der ersten Teamabgabe fest.
      </p>
      <p v-if="!memberChoices.length" class="text-xs text-muted">
        Keine eingeschriebenen Teilnehmenden verfügbar.
      </p>
      <UCheckbox
        v-for="person in memberChoices"
        :key="person.user_id"
        :model-value="members.includes(person.user_id)"
        :disabled="disabled || !!current?.locked"
        :label="person.name"
        @update:model-value="toggleMember(person.user_id, $event === true)"
      />
    </fieldset>
    <div class="flex flex-wrap gap-2">
      <UButton type="submit" color="primary" variant="solid" :disabled="disabled">Gruppe speichern</UButton>
      <UButton
        v-if="current && !current.locked"
        type="button"
        color="error"
        variant="solid"
        :disabled="disabled"
        @click="$emit('remove', current)"
        >Gruppe entfernen</UButton
      >
      <UButton type="button" color="neutral" variant="outline" :disabled="disabled" @click="$emit('cancel')"
        >Abbrechen</UButton
      >
    </div>
  </UForm>
</template>
