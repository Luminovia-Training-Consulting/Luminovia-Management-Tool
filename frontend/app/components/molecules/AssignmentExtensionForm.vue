<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { zonedInstantForScheduleEdit } from '../../../shared/courses/dates'
import { localDatetimeInput, type Task } from '~/lib/course-assignments'
import type { CourseWorkspace } from '~/lib/course-workspace'
import { courseTime } from '~/lib/course-library'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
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
const targetItems = computed(() => [
  selectItem('Person auswählen', ''),
  ...people.value.map((person) => selectItem(person.name, person.user_id)),
])
const selectedExtension = computed(() => props.task.extensions.find((e) => e.user_id === target.value))

const local = (instant?: string | null) => (instant ? localDatetimeInput(instant, props.zone) : '')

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
        <USelect
          :model-value="toSelectValue(target)"
          :items="targetItems"
          value-key="value"
          label-key="label"
          :disabled="disabled"
          required
          class="w-full"
          @update:model-value="target = fromSelectValue($event)"
        />
      </FieldLabel>
      <p v-if="selectedExtension" class="text-xs text-muted-foreground">
        Aktuelle Verlängerung: {{ courseTime(selectedExtension.due_at, zone) }}
      </p>
      <FieldLabel :label="`Neue Frist (${zone})`">
        <UInput v-model="extension" type="datetime-local" :disabled="disabled" required class="w-full" />
      </FieldLabel>
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        class="justify-self-start"
        :disabled="disabled || !target"
        >Frist verlängern</UButton
      >
    </form>
  </section>
</template>
