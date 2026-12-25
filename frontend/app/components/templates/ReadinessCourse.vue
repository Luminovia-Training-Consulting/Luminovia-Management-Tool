<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import LecturerDirectLinks from '~/components/molecules/LecturerDirectLinks.vue'
import ReadinessCourseAccessCard from '~/components/organisms/ReadinessCourseAccessCard.vue'
import ReadinessCoursePreparationCard from '~/components/organisms/ReadinessCoursePreparationCard.vue'
import ReadinessCourseSummaryCard from '~/components/organisms/ReadinessCourseSummaryCard.vue'
import ReadinessCourseTasksCard from '~/components/organisms/ReadinessCourseTasksCard.vue'
import { READINESS_EXAM_LABELS, useReadinessCourse } from '~/composables/readiness/useReadinessCourse'
import { portalCardClass } from '~/lib/tones'

const ReadinessSettings = defineAsyncComponent(() => import('~/components/organisms/ReadinessSettings.vue'))

const props = defineProps<{ id: string }>()

const {
  actor,
  row,
  status,
  reload,
  busy,
  notice,
  warning,
  transferError,
  rowError,
  onlyOpenChecks,
  visibleChecks,
  link,
  copiedSummary,
  copyReadinessSummary,
  exportChecklistCsv,
  canEditCompanyAccess,
  canEditDirectMeetingUrl,
  showCompanyDeliveryLink,
  accessTaskExists,
  companyPlatform,
  meetingUrl,
  directMeetingUrl,
  accessBusy,
  accessNotice,
  accessError,
  savePlatformAccess,
  saveDirectMeetingUrl,
  createAccessTask,
  canMarkExam,
  confirm,
  examMarked,
  unpreparedDays,
  dayBulkBusy,
  dayBulkNotice,
  dayBulkError,
  markAllDaysPrepared,
  pendingDays,
  pendingAccess,
  pendingTasks,
  optimisticDays,
  optimisticAccess,
  optimisticTasks,
  toggleAccessRow,
  toggleDayRow,
  toggleTaskRow,
  outline,
  upload,
  change,
  taskSearch,
  taskStateFilter,
  mineTasksOnly,
  filteredTasks,
  selectableTasks,
  selectedTaskIds,
  taskBulkMode,
  taskBulkConfirmArchive,
  taskBulkNotice,
  taskBulkError,
  taskBulkBusy,
  bulkOpenTasks,
  bulkDoneTasks,
  bulkCancellableTasks,
  bulkArchivableTasks,
  setTaskSelected,
  selectAllTasks,
  clearTaskSelection,
  resetTaskFilters,
  bulkSetTaskStatus,
  bulkArchiveTasks,
  assignTitle,
  assignUser,
  assignDue,
  assignRequired,
  assignError,
  submitNewTask,
  editingTaskId,
  editTaskTitle,
  editTaskResponsible,
  editTaskDue,
  editTaskRequired,
  editTaskError,
  confirmArchiveTaskId,
  startEditTask,
  cancelEditTask,
  saveEditedTask,
  archiveTask,
} = useReadinessCourse(() => props.id)

function onMarkExam(checked: boolean) {
  if (checked && row.value?.exam_decision?.state !== 'prepared' && !examMarked.value)
    change({ kind: 'prepareExam' })
}
</script>

<template>
  <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
  <UAlert v-if="rowError" color="error" variant="subtle" role="alert" :description="rowError" />
  <AsyncState v-if="!row" :state="status" @retry="reload" />
  <div v-else class="grid min-w-0 gap-4 wrap-anywhere text-sm">
    <ReadinessCourseSummaryCard
      :id="id"
      :course="row"
      :link="link"
      :copied-summary="copiedSummary"
      :only-open-checks="onlyOpenChecks"
      :visible-checks="visibleChecks"
      :busy="busy"
      :has-warning="!!warning"
      @update:only-open-checks="onlyOpenChecks = $event"
      @export-csv="exportChecklistCsv"
      @copy-summary="copyReadinessSummary"
      @change="change"
    >
      <template #settings>
        <ReadinessSettings
          v-if="row.can_manage"
          :course="row"
          :disabled="busy || !!warning"
          @change="change"
        />
      </template>
    </ReadinessCourseSummaryCard>
    <ReadinessCourseAccessCard
      :id="id"
      :can-manage="row.can_manage"
      :can-edit-company-access="canEditCompanyAccess"
      :can-edit-direct-meeting-url="canEditDirectMeetingUrl"
      :show-company-delivery-link="showCompanyDeliveryLink"
      :access-task-exists="accessTaskExists"
      :company-platform="companyPlatform"
      :meeting-url="meetingUrl"
      :direct-meeting-url="directMeetingUrl"
      :access-busy="accessBusy"
      :access-notice="accessNotice"
      :access-error="accessError"
      :busy="busy"
      :has-warning="!!warning"
      @update:company-platform="companyPlatform = $event"
      @update:meeting-url="meetingUrl = $event"
      @update:direct-meeting-url="directMeetingUrl = $event"
      @save-platform-access="savePlatformAccess"
      @save-direct-meeting-url="saveDirectMeetingUrl"
      @create-access-task="createAccessTask"
    >
      <template #heading>
        <h3 class="font-display text-base font-bold tracking-tight">
          Zugang für Lehrkraft (Unternehmen &amp; Management)
        </h3>
      </template>
    </ReadinessCourseAccessCard>
    <UCard
      v-if="row.settings.instructions"
      :class="portalCardClass({ accent: 'lilac' })"
      :ui="{ body: 'grid gap-3' }"
    >
      <h3 class="font-display text-base font-bold tracking-tight">
        Hinweise · Version {{ row.settings.instruction_version }}
      </h3>
      <p class="whitespace-pre-wrap">{{ row.settings.instructions }}</p>
      <template v-if="row.can_acknowledge && row.lecturers.some((item) => item.id === actor)">
        <UButton
          v-if="row.lecturers.some((item) => item.id === actor && !item.acknowledged)"
          color="primary"
          variant="solid"
          icon="i-lucide-check-circle-2"
          class="justify-self-start rounded-full"
          :disabled="busy || !!warning"
          @click="change({ kind: 'instructions', confirmed: true })"
        >
          Hinweise gelesen
        </UButton>
        <UButton
          v-else
          color="neutral"
          variant="outline"
          size="sm"
          class="min-h-11 lg:min-h-9 justify-self-start rounded-full"
          :disabled="busy || !!warning"
          @click="change({ kind: 'instructions', confirmed: false })"
        >
          Bestätigung zurücknehmen
        </UButton>
      </template>
    </UCard>
    <UCard
      v-if="row.lecturers.length"
      :class="portalCardClass({ accent: 'pink' })"
      :ui="{ body: 'grid gap-3' }"
    >
      <h3 class="font-display text-base font-bold tracking-tight">Zugewiesene Lehrkräfte</h3>
      <div
        v-for="(lecturer, idx) in row.lecturers"
        :key="lecturer.id"
        class="flex flex-wrap items-center justify-between gap-2"
        :class="idx > 0 && 'border-t border-hairline/80 pt-3'"
      >
        <div class="flex flex-wrap items-center gap-2">
          <p class="font-medium">{{ lecturer.display_name }}</p>
          <UBadge :color="lecturer.acknowledged ? 'success' : 'warning'" variant="subtle">
            {{ lecturer.acknowledged ? 'Hinweise bestätigt' : 'Ausstehend' }}
          </UBadge>
        </div>
        <LecturerDirectLinks v-if="lecturer.id !== actor" :lecturer-id="lecturer.id" />
      </div>
    </UCard>
    <ReadinessCoursePreparationCard
      :course="row"
      :actor="actor"
      :busy="busy"
      :day-bulk-busy="dayBulkBusy"
      :day-bulk-notice="dayBulkNotice"
      :day-bulk-error="dayBulkError"
      :has-warning="!!warning"
      :transfer-error="transferError"
      :unprepared-days-count="unpreparedDays.length"
      :pending-days="pendingDays"
      :pending-access="pendingAccess"
      :optimistic-days="optimisticDays"
      :optimistic-access="optimisticAccess"
      @mark-all-days-prepared="markAllDaysPrepared"
      @toggle-access="(lecturerId, prepared) => void toggleAccessRow(lecturerId, prepared)"
      @toggle-day="(day, lecturerId, prepared) => void toggleDayRow(day, lecturerId, prepared)"
      @outline="outline"
      @upload="upload"
    >
      <template #exam>
        <div v-if="row.exam_decision" class="grid gap-2 border-t border-hairline/80 pt-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p class="font-medium">Prüfung / Klausur</p>
            <UBadge
              :color="
                row.exam_decision.state === 'prepared' || row.exam_decision.state === 'none'
                  ? 'success'
                  : 'warning'
              "
              variant="subtle"
            >
              {{ READINESS_EXAM_LABELS[row.exam_decision.state] }}
            </UBadge>
          </div>
          <UCheckbox
            v-if="canMarkExam"
            :model-value="row.exam_decision.state === 'prepared' || examMarked"
            :disabled="busy || !!warning || row.exam_decision.state === 'prepared' || examMarked"
            label="Klausur erstellt / Prüfung vorbereitet"
            @update:model-value="(checked) => onMarkExam(checked === true)"
          />
          <p v-if="examMarked && row.exam_decision.state !== 'prepared'" class="text-xs text-muted">
            Vorbereitung vermerkt. Falls eine schriftliche/zeitgesteuerte Klausur erforderlich ist, lege sie
            zusätzlich
            <NuxtLink :to="{ path: '/lms', query: { run: id } }" class="underline">im Kursraum</NuxtLink> ab.
          </p>
          <template v-if="row.exam_decision.can_confirm_none">
            <UButton
              v-if="!confirm"
              color="neutral"
              variant="outline"
              size="sm"
              class="min-h-11 lg:min-h-9 justify-self-start rounded-full"
              :disabled="busy || !!warning"
              @click="confirm = true"
            >
              Keine Prüfung vorgesehen
            </UButton>
            <div v-else class="flex flex-wrap gap-2">
              <UButton
                size="sm"
                color="primary"
                variant="solid"
                class="min-h-11 lg:min-h-9 rounded-full"
                :disabled="busy || !!warning"
                @click="change({ kind: 'noExam' })"
              >
                Ohne Prüfung bestätigen
              </UButton>
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                class="min-h-11 lg:min-h-9 rounded-full"
                @click="confirm = false"
              >
                Abbrechen
              </UButton>
            </div>
          </template>
        </div>
      </template>
    </ReadinessCoursePreparationCard>
    <ReadinessCourseTasksCard
      :course="row"
      :busy="busy"
      :has-warning="!!warning"
      :task-bulk-mode="taskBulkMode"
      :task-bulk-busy="taskBulkBusy"
      :task-bulk-confirm-archive="taskBulkConfirmArchive"
      :task-bulk-notice="taskBulkNotice"
      :task-bulk-error="taskBulkError"
      :selectable-count="selectableTasks.length"
      :selected-task-ids="selectedTaskIds"
      :bulk-open-count="bulkOpenTasks.length"
      :bulk-done-count="bulkDoneTasks.length"
      :bulk-cancellable-count="bulkCancellableTasks.length"
      :bulk-archivable-count="bulkArchivableTasks.length"
      :task-search="taskSearch"
      :task-state-filter="taskStateFilter"
      :mine-tasks-only="mineTasksOnly"
      :filtered-tasks="filteredTasks"
      :pending-tasks="pendingTasks"
      :optimistic-tasks="optimisticTasks"
      :assign-title="assignTitle"
      :assign-user="assignUser"
      :assign-due="assignDue"
      :assign-required="assignRequired"
      :assign-error="assignError"
      :editing-task-id="editingTaskId"
      :edit-task-title="editTaskTitle"
      :edit-task-responsible="editTaskResponsible"
      :edit-task-due="editTaskDue"
      :edit-task-required="editTaskRequired"
      :edit-task-error="editTaskError"
      :confirm-archive-task-id="confirmArchiveTaskId"
      @update:task-bulk-mode="taskBulkMode = $event"
      @update:task-bulk-confirm-archive="taskBulkConfirmArchive = $event"
      @update:task-search="taskSearch = $event"
      @update:task-state-filter="taskStateFilter = $event"
      @update:mine-tasks-only="mineTasksOnly = $event"
      @update:assign-title="assignTitle = $event"
      @update:assign-user="assignUser = $event"
      @update:assign-due="assignDue = $event"
      @update:assign-required="assignRequired = $event"
      @update:edit-task-title="editTaskTitle = $event"
      @update:edit-task-responsible="editTaskResponsible = $event"
      @update:edit-task-due="editTaskDue = $event"
      @update:edit-task-required="editTaskRequired = $event"
      @update:confirm-archive-task-id="confirmArchiveTaskId = $event"
      @submit-new-task="submitNewTask"
      @select-all-tasks="selectAllTasks"
      @bulk-set-task-status="bulkSetTaskStatus"
      @bulk-archive-tasks="bulkArchiveTasks"
      @clear-task-selection="clearTaskSelection"
      @reset-filters="resetTaskFilters"
      @set-task-selected="setTaskSelected"
      @toggle-task-status="(taskId, nextStatus) => void toggleTaskRow(taskId, nextStatus)"
      @start-edit-task="startEditTask"
      @cancel-edit-task="cancelEditTask"
      @save-edited-task="saveEditedTask"
      @archive-task="archiveTask"
    />
    <UButton
      color="primary"
      variant="soft"
      icon="i-lucide-refresh-cw"
      class="justify-self-start rounded-full"
      @click="reload"
    >
      Stand aktualisieren
    </UButton>
  </div>
</template>
