<script setup lang="ts">
import { computed } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import { courseTime } from '~/lib/course-library'
import type { CourseReadiness, ReadinessTask, ReadinessTaskStatus } from '~/lib/course-readiness'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

const props = defineProps<{
  task: ReadinessTask
  canManage: boolean
  timeZone: string
  responsiblePeople: CourseReadiness['responsible_people']
  effectiveStatus: ReadinessTaskStatus
  pending: boolean
  busy: boolean
  taskBulkBusy: boolean
  hasWarning: boolean
  taskBulkMode: boolean
  selected: boolean
  isEditing: boolean
  editTaskTitle: string
  editTaskResponsible: string
  editTaskDue: string
  editTaskRequired: boolean
  editTaskError: string
  confirmingArchive: boolean
}>()

const emit = defineEmits<{
  'update:editTaskTitle': [value: string]
  'update:editTaskResponsible': [value: string]
  'update:editTaskDue': [value: string]
  'update:editTaskRequired': [value: boolean]
  setSelected: [selected: boolean]
  setStatus: [status: ReadinessTaskStatus]
  startEdit: []
  cancelEdit: []
  saveEdit: []
  requestArchive: []
  cancelArchive: []
  confirmArchive: []
}>()

const taskStatusOptions: { value: ReadinessTaskStatus; label: string }[] = [
  { value: 'prepared', label: 'Vorbereitet' },
  { value: 'open', label: 'Nicht vorbereitet' },
  { value: 'cancelled', label: 'Abgebrochen' },
]

const taskStatusMeta: Record<
  ReadinessTaskStatus,
  { label: string; color: 'success' | 'warning' | 'neutral'; variant: 'subtle' | 'outline' }
> = {
  prepared: { label: 'Vorbereitet', color: 'success', variant: 'subtle' },
  open: { label: 'Nicht vorbereitet', color: 'warning', variant: 'subtle' },
  cancelled: { label: 'Abgebrochen', color: 'neutral', variant: 'outline' },
}

const responsibleItems = computed(() => {
  const people = props.responsiblePeople
  const items = people.map((person) => selectItem(person.display_name, person.id))
  if (!people.some((person) => person.id === props.task.responsible_user_id)) {
    return [selectItem(props.task.responsible_name, props.task.responsible_user_id), ...items]
  }
  return items
})
</script>

<template>
  <div class="grid gap-3 border-t border-hairline/80 pt-3">
    <form v-if="canManage && isEditing" class="grid min-w-0 gap-3" @submit.prevent="emit('saveEdit')">
      <FieldLabel label="Titel">
        <UInput
          :model-value="editTaskTitle"
          :maxlength="500"
          required
          :disabled="busy || hasWarning"
          class="w-full"
          @update:model-value="emit('update:editTaskTitle', String($event ?? ''))"
        />
      </FieldLabel>
      <FieldLabel label="Zuständige Person">
        <USelect
          :model-value="toSelectValue(editTaskResponsible)"
          :items="responsibleItems"
          value-key="value"
          label-key="label"
          :disabled="busy || hasWarning"
          class="w-full"
          @update:model-value="emit('update:editTaskResponsible', fromSelectValue($event))"
        />
      </FieldLabel>
      <FieldLabel label="Fälligkeit (Ortszeit dieses Geräts)">
        <UInput
          :model-value="editTaskDue"
          type="datetime-local"
          :disabled="busy || hasWarning"
          class="w-full"
          @update:model-value="emit('update:editTaskDue', String($event ?? ''))"
        />
      </FieldLabel>
      <UCheckbox
        :model-value="editTaskRequired"
        :disabled="busy || hasWarning"
        label="Erforderlich"
        @update:model-value="emit('update:editTaskRequired', $event === true)"
      />
      <UAlert v-if="editTaskError" color="error" variant="subtle" role="alert" :description="editTaskError" />
      <div class="flex flex-wrap gap-2">
        <UButton
          type="submit"
          size="sm"
          color="primary"
          variant="solid"
          class="min-h-9 rounded-full"
          :disabled="busy || hasWarning"
        >
          Speichern
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="min-h-9 rounded-full"
          :disabled="busy"
          @click="emit('cancelEdit')"
        >
          Abbrechen
        </UButton>
      </div>
    </form>
    <div v-else class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-start gap-2.5">
        <UCheckbox
          v-if="taskBulkMode && (task.can_complete || canManage)"
          :model-value="selected"
          :disabled="busy || taskBulkBusy || hasWarning"
          :aria-label="task.title + ' auswählen'"
          class="mt-0.5 min-h-6 shrink-0 gap-0"
          @update:model-value="emit('setSelected', $event === true)"
        />
        <div class="space-y-1">
          <div class="flex flex-wrap items-center gap-2">
            <p :class="effectiveStatus === 'cancelled' ? 'text-muted-foreground line-through' : ''">
              {{ task.title }}
            </p>
            <UBadge
              :color="taskStatusMeta[effectiveStatus].color"
              :variant="taskStatusMeta[effectiveStatus].variant"
            >
              {{ pending ? 'Speichert …' : taskStatusMeta[effectiveStatus].label }}
            </UBadge>
            <UBadge v-if="task.required" color="neutral" variant="outline">Erforderlich</UBadge>
          </div>
          <p class="text-muted-foreground tabular-nums">
            {{ task.responsible_name }} {{ task.due_at ? courseTime(task.due_at, timeZone) : '' }}
          </p>
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <div
          v-if="task.can_complete"
          role="group"
          :aria-label="`Status für ${task.title}`"
          class="inline-flex flex-wrap items-center gap-1 rounded-2xl border border-hairline bg-surface-muted/40 p-0.5 sm:rounded-full"
        >
          <UButton
            v-for="opt in taskStatusOptions"
            :key="opt.value"
            type="button"
            size="sm"
            :color="effectiveStatus === opt.value ? 'primary' : 'neutral'"
            :variant="effectiveStatus === opt.value ? 'solid' : 'ghost'"
            class="min-h-8 rounded-full px-2.5 text-xs"
            :aria-pressed="effectiveStatus === opt.value"
            :disabled="pending || hasWarning || effectiveStatus === opt.value"
            @click="emit('setStatus', opt.value)"
          >
            {{ opt.label }}
          </UButton>
        </div>
        <template v-if="canManage">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            class="min-h-9 rounded-full"
            :disabled="busy || hasWarning"
            @click="emit('startEdit')"
          >
            Bearbeiten
          </UButton>
          <template v-if="confirmingArchive">
            <UButton
              color="error"
              variant="solid"
              size="sm"
              class="min-h-9 rounded-full"
              :disabled="busy || hasWarning"
              @click="emit('confirmArchive')"
            >
              Archivieren bestätigen
            </UButton>
            <UButton
              color="neutral"
              variant="ghost"
              size="sm"
              class="min-h-9 rounded-full"
              :disabled="busy"
              @click="emit('cancelArchive')"
            >
              Abbrechen
            </UButton>
          </template>
          <UButton
            v-else
            color="error"
            variant="outline"
            size="sm"
            class="min-h-9 rounded-full"
            :disabled="busy || hasWarning"
            @click="emit('requestArchive')"
          >
            Archivieren
          </UButton>
        </template>
      </div>
    </div>
  </div>
</template>
