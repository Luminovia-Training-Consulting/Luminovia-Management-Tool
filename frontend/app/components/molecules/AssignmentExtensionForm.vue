<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { DateTime } from 'luxon'
import { zonedInstantForScheduleEdit } from '../../../shared/courses/dates'
import type { Task } from '~/lib/course-assignments'
import type { CourseWorkspace } from '~/lib/course-workspace'
import { courseTime } from '~/lib/course-library'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'

const props = defineProps<{
  task: Task
  zone: string
  roster: NonNullable<CourseWorkspace['roster']>
  disabled: boolean
  actor?: string
}>()

const emit = defineEmits<{
  extend: [user: string, date: string]
  error: [message: string]
}>()

const target = ref('')
const extension = ref('')

const people = computed(() =>
  props.roster.filter((p) => p.status === 'enrolled' && p.user_id !== props.actor),
)
const selectedExtension = computed(() => props.task.extensions.find((e) => e.user_id === target.value))

const local = (instant?: string | null) =>
  instant ? DateTime.fromISO(instant, { zone: props.zone }).toFormat("yyyy-MM-dd'T'HH:mm") : ''

const personName = (userId: string) => props.roster.find((p) => p.user_id === userId)?.name ?? userId

watch(
  () => props.task.assignment_id,
  () => {
    target.value = ''
    extension.value = ''
  },
)

watch([target, () => props.task.extensions, () => props.zone], ([userId]) => {
  const existing = props.task.extensions.find((e) => e.user_id === userId)
  extension.value = existing ? local(existing.due_at) : ''
})

function submit() {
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
    emit('extend', target.value, date)
  } catch {
    emit('error', 'Bitte Person und eine spätere, eindeutige Frist in der Kurszeitzone prüfen.')
  }
}
</script>

<template>
  <section class="grid gap-3 border-t pt-3">
    <h4 class="font-semibold">Fristverlängerungen</h4>
    <ul v-if="task.extensions.length" class="grid gap-1 text-xs text-muted-foreground">
      <li v-for="item in task.extensions" :key="item.user_id">
        {{ personName(item.user_id) }} · {{ courseTime(item.due_at, zone) }}
      </li>
    </ul>
    <form class="grid gap-3" @submit.prevent="submit">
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
</template>
