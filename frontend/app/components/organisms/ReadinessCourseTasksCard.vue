<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import ReadinessCourseTaskAssignDisclosure from '~/components/organisms/ReadinessCourseTaskAssignDisclosure.vue'
import ReadinessCourseTaskBulkBar from '~/components/organisms/ReadinessCourseTaskBulkBar.vue'
import ReadinessCourseTaskRow from '~/components/organisms/ReadinessCourseTaskRow.vue'
import {
  taskStatus,
  type CourseReadiness,
  type ReadinessTask,
  type ReadinessTaskStatus,
} from '~/lib/course-readiness'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  course: CourseReadiness
  busy: boolean
  hasWarning: boolean
  taskBulkMode: boolean
  taskBulkBusy: boolean
  taskBulkConfirmArchive: boolean
  taskBulkNotice: string
  taskBulkError: string
  selectableCount: number
  selectedTaskIds: ReadonlySet<string>
  bulkOpenCount: number
  bulkDoneCount: number
  bulkCancellableCount: number
  bulkArchivableCount: number
  taskSearch: string
  taskStateFilter: 'all' | ReadinessTaskStatus
  mineTasksOnly: boolean
  filteredTasks: ReadinessTask[]
  pendingTasks: ReadonlySet<string>
  optimisticTasks: ReadonlyMap<string, ReadinessTaskStatus>
  assignTitle: string
  assignUser: string
  assignDue: string
  assignRequired: boolean
  assignError: string
  editingTaskId: string
  editTaskTitle: string
  editTaskResponsible: string
  editTaskDue: string
  editTaskRequired: boolean
  editTaskError: string
  confirmArchiveTaskId: string
}>()

const emit = defineEmits<{
  'update:taskBulkMode': [value: boolean]
  'update:taskBulkConfirmArchive': [value: boolean]
  'update:taskSearch': [value: string]
  'update:taskStateFilter': [value: 'all' | ReadinessTaskStatus]
  'update:mineTasksOnly': [value: boolean]
  'update:assignTitle': [value: string]
  'update:assignUser': [value: string]
  'update:assignDue': [value: string]
  'update:assignRequired': [value: boolean]
  'update:editTaskTitle': [value: string]
  'update:editTaskResponsible': [value: string]
  'update:editTaskDue': [value: string]
  'update:editTaskRequired': [value: boolean]
  'update:confirmArchiveTaskId': [value: string]
  submitNewTask: []
  selectAllTasks: []
  bulkSetTaskStatus: [status: ReadinessTaskStatus]
  bulkArchiveTasks: []
  clearTaskSelection: []
  resetFilters: []
  setTaskSelected: [taskId: string, selected: boolean]
  toggleTaskStatus: [taskId: string, status: ReadinessTaskStatus]
  startEditTask: [task: ReadinessTask]
  cancelEditTask: []
  saveEditedTask: [task: ReadinessTask]
  archiveTask: [task: ReadinessTask]
}>()

const activeGradientClass =
  'bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110'

function effectiveTaskStatus(task: ReadinessTask): ReadinessTaskStatus {
  return props.optimisticTasks.get(task.id) ?? taskStatus(task)
}
</script>

<template>
  <UCard
    v-if="course.tasks.length || course.can_manage"
    :class="portalCardClass({ accent: 'peach' })"
    :ui="{ body: 'grid gap-3' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-base font-bold tracking-tight">Aufgaben</h3>
      <UButton
        v-if="selectableCount"
        type="button"
        :color="taskBulkMode ? 'primary' : 'neutral'"
        :variant="taskBulkMode ? 'solid' : 'outline'"
        size="sm"
        class="min-h-9 rounded-full"
        :class="taskBulkMode ? activeGradientClass : undefined"
        :disabled="busy || taskBulkBusy || hasWarning"
        :aria-pressed="taskBulkMode"
        @click="emit('update:taskBulkMode', !taskBulkMode)"
      >
        Mehrfachauswahl
      </UButton>
    </div>
    <ReadinessCourseTaskAssignDisclosure
      v-if="course.can_manage && course.responsible_people.length"
      :responsible-people="course.responsible_people"
      :assign-title="assignTitle"
      :assign-user="assignUser"
      :assign-due="assignDue"
      :assign-required="assignRequired"
      :assign-error="assignError"
      :busy="busy"
      :has-warning="hasWarning"
      @update:assign-title="emit('update:assignTitle', $event)"
      @update:assign-user="emit('update:assignUser', $event)"
      @update:assign-due="emit('update:assignDue', $event)"
      @update:assign-required="emit('update:assignRequired', $event)"
      @submit="emit('submitNewTask')"
    />
    <UAlert
      v-if="taskBulkNotice"
      color="success"
      variant="subtle"
      role="status"
      :description="taskBulkNotice"
    />
    <UAlert v-if="taskBulkError" color="error" variant="subtle" role="alert" :description="taskBulkError" />
    <ReadinessCourseTaskBulkBar
      v-if="taskBulkMode"
      :can-manage="course.can_manage"
      :busy="busy"
      :task-bulk-busy="taskBulkBusy"
      :has-warning="hasWarning"
      :selected-count="selectedTaskIds.size"
      :bulk-open-count="bulkOpenCount"
      :bulk-done-count="bulkDoneCount"
      :bulk-cancellable-count="bulkCancellableCount"
      :bulk-archivable-count="bulkArchivableCount"
      :confirm-archive="taskBulkConfirmArchive"
      @update:confirm-archive="emit('update:taskBulkConfirmArchive', $event)"
      @select-all="emit('selectAllTasks')"
      @bulk-status="emit('bulkSetTaskStatus', $event)"
      @bulk-archive="emit('bulkArchiveTasks')"
      @clear-selection="emit('clearTaskSelection')"
    />
    <div
      v-if="course.tasks.length"
      class="flex flex-wrap items-center gap-2 border-t border-hairline/70 pt-3 text-xs"
    >
      <SearchField
        v-if="course.tasks.length > 5"
        :model-value="taskSearch"
        class="min-w-44 flex-1"
        label="Aufgaben durchsuchen"
        placeholder="Titel oder zuständige Person"
        @update:model-value="emit('update:taskSearch', $event)"
      />
      <UButton
        size="sm"
        :color="taskStateFilter === 'all' ? 'primary' : 'neutral'"
        :variant="taskStateFilter === 'all' ? 'solid' : 'outline'"
        class="min-h-9 rounded-full"
        :aria-pressed="taskStateFilter === 'all'"
        @click="emit('update:taskStateFilter', 'all')"
      >
        Alle ({{ course.tasks.length }})
      </UButton>
      <UButton
        size="sm"
        :color="taskStateFilter === 'open' ? 'primary' : 'neutral'"
        :variant="taskStateFilter === 'open' ? 'solid' : 'outline'"
        class="min-h-9 rounded-full"
        :aria-pressed="taskStateFilter === 'open'"
        @click="emit('update:taskStateFilter', 'open')"
      >
        Offen
      </UButton>
      <UButton
        size="sm"
        :color="taskStateFilter === 'prepared' ? 'primary' : 'neutral'"
        :variant="taskStateFilter === 'prepared' ? 'solid' : 'outline'"
        class="min-h-9 rounded-full"
        :aria-pressed="taskStateFilter === 'prepared'"
        @click="emit('update:taskStateFilter', 'prepared')"
      >
        Vorbereitet
      </UButton>
      <UButton
        size="sm"
        :color="taskStateFilter === 'cancelled' ? 'primary' : 'neutral'"
        :variant="taskStateFilter === 'cancelled' ? 'solid' : 'outline'"
        class="min-h-9 rounded-full"
        :aria-pressed="taskStateFilter === 'cancelled'"
        @click="emit('update:taskStateFilter', 'cancelled')"
      >
        Abgebrochen
      </UButton>
      <UButton
        size="sm"
        :color="mineTasksOnly ? 'primary' : 'neutral'"
        :variant="mineTasksOnly ? 'solid' : 'outline'"
        class="min-h-9 rounded-full"
        :class="mineTasksOnly ? activeGradientClass : undefined"
        :aria-pressed="mineTasksOnly"
        @click="emit('update:mineTasksOnly', !mineTasksOnly)"
      >
        Meine Aufgaben
      </UButton>
    </div>
    <p v-if="!course.tasks.length" class="border-t border-hairline/80 pt-3 text-muted-foreground">
      Noch keine Aufgaben angelegt.
    </p>
    <div
      v-else-if="!filteredTasks.length"
      class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-3 text-muted-foreground"
    >
      <p>Keine Aufgaben entsprechen den aktuellen Filtern.</p>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="min-h-9 rounded-full"
        @click="emit('resetFilters')"
      >
        Filter zurücksetzen
      </UButton>
    </div>
    <ReadinessCourseTaskRow
      v-for="task in filteredTasks"
      :key="task.id"
      :task="task"
      :can-manage="course.can_manage"
      :time-zone="course.time_zone"
      :responsible-people="course.responsible_people"
      :effective-status="effectiveTaskStatus(task)"
      :pending="pendingTasks.has(task.id)"
      :busy="busy"
      :task-bulk-busy="taskBulkBusy"
      :has-warning="hasWarning"
      :task-bulk-mode="taskBulkMode"
      :selected="selectedTaskIds.has(task.id)"
      :is-editing="editingTaskId === task.id"
      :edit-task-title="editTaskTitle"
      :edit-task-responsible="editTaskResponsible"
      :edit-task-due="editTaskDue"
      :edit-task-required="editTaskRequired"
      :edit-task-error="editTaskError"
      :confirming-archive="confirmArchiveTaskId === task.id"
      @update:edit-task-title="emit('update:editTaskTitle', $event)"
      @update:edit-task-responsible="emit('update:editTaskResponsible', $event)"
      @update:edit-task-due="emit('update:editTaskDue', $event)"
      @update:edit-task-required="emit('update:editTaskRequired', $event)"
      @set-selected="emit('setTaskSelected', task.id, $event)"
      @set-status="emit('toggleTaskStatus', task.id, $event)"
      @start-edit="emit('startEditTask', task)"
      @cancel-edit="emit('cancelEditTask')"
      @save-edit="emit('saveEditedTask', task)"
      @request-archive="emit('update:confirmArchiveTaskId', task.id)"
      @cancel-archive="emit('update:confirmArchiveTaskId', '')"
      @confirm-archive="emit('archiveTask', task)"
    />
  </UCard>
</template>
