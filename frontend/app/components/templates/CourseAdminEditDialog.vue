<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseAdminBasicsSection from '~/components/organisms/CourseAdminBasicsSection.vue'
import CourseAdminCompanySection from '~/components/organisms/CourseAdminCompanySection.vue'
import CourseAdminScheduleSection from '~/components/organisms/CourseAdminScheduleSection.vue'
import { COURSE_ADMIN_JOB_STATUS_LABELS, useCourseAdminForm } from '~/composables/courses/useCourseAdminForm'
import { courseTitle, type CourseDetail } from '~/lib/course-library'
import { portalCardClass } from '~/lib/tones'

const CourseDelivery = defineAsyncComponent(() => import('~/components/templates/CourseDelivery.vue'))
const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const JobStaffing = defineAsyncComponent(() => import('~/components/templates/JobStaffing.vue'))
const JobCommission = defineAsyncComponent(() => import('~/components/templates/JobCommission.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const props = defineProps<{ course: CourseDetail }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ saved: []; editLinkedSchedule: [run: CourseDetail] }>()

const tabs = [
  { value: 'details', slot: 'details' as const, label: 'Titel & Inhalte' },
  { value: 'company', slot: 'company' as const, label: 'Auftraggeber & Chat' },
  { value: 'delivery', slot: 'delivery' as const, label: 'Ort & Zugang' },
  { value: 'schedule', slot: 'schedule' as const, label: 'Termine' },
  { value: 'jobs', slot: 'jobs' as const, label: 'Honorar & Dozent' },
]

const {
  capabilities,
  isAdmin,
  canManageJobs,
  canManageCommission,
  activeTab,
  title,
  description,
  syllabus,
  prerequisites,
  examRequired,
  language,
  deliveryType,
  venue,
  timeZone,
  companyId,
  archived,
  slots,
  topicIds,
  topics,
  companies,
  proposal,
  proposalLoading,
  jobDetails,
  jobsLoading,
  jobsError,
  matching,
  matchingLanguages,
  matchingTopics,
  matchingEvidence,
  chatProtection,
  chatSaving,
  canDeleteJob,
  deletionCtx,
  directEditTarget,
  archiveTarget,
  deleteTarget,
  jobActionBusy,
  saving,
  error,
  notice,
  canEditRunOverrides,
  canEditMatching,
  isMatchingOverride,
  topicPickerItems,
  matchingTopicPickerItems,
  loadJobDetails,
  applyCompanyProposal,
  addTopic,
  removeTopic,
  addMatchingTopic,
  removeMatchingTopic,
  saveTemplateChanges,
  saveRunChanges,
  saveMatching,
  toggleChatProtection,
  openDeleteJob,
  refreshJob,
  onJobEdited,
  onJobDeleted,
  confirmArchiveJob,
  requestClose,
} = useCourseAdminForm({
  course: () => props.course,
  open,
  onSaved: () => emit('saved'),
})

function handleOpenChange(next: boolean) {
  if (next) open.value = true
  else requestClose()
}
</script>

<template>
  <UModal
    :open="open"
    title="Kurs & Auftrag bearbeiten"
    :description="courseTitle(course)"
    :ui="{
      content: 'max-h-[92dvh] w-[min(64rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
    @update:open="handleOpenChange"
  >
    <template #body>
      <div class="grid min-w-0 gap-4 text-sm">
        <div v-if="isAdmin" class="flex flex-wrap items-center gap-2">
          <UBadge color="warning" variant="subtle" label="Admin-Override aktiv" />
          <span class="text-xs text-muted">
            Änderungen an Live-Vorlagen, Durchführung und Qualifikationen werden revisionssicher
            protokolliert.
          </span>
        </div>
        <UAlert v-if="notice" color="success" variant="subtle" role="status" :title="notice" />
        <UAlert v-if="error" color="error" variant="subtle" role="alert" :title="error" />
        <UTabs
          :model-value="activeTab"
          :items="tabs"
          aria-label="Bearbeitungsbereiche"
          activation-mode="manual"
          :ui="{
            root: 'min-w-0 gap-4',
            list: 'flex w-full flex-nowrap gap-1.5 overflow-x-auto rounded-2xl border border-default bg-surface-muted/80 p-1.5',
            trigger: 'min-h-11 flex-1 shrink-0 whitespace-nowrap rounded-xl px-2 text-xs lg:min-h-9',
            content: 'min-w-0',
          }"
          @update:model-value="activeTab = String($event)"
        >
          <template #details>
            <CourseAdminBasicsSection
              :has-template="Boolean(course.template_id)"
              :has-jobs="course.jobs.length > 0"
              :has-matching="Boolean(matching)"
              :title="title"
              :description="description"
              :syllabus="syllabus"
              :prerequisites="prerequisites"
              :exam-required="examRequired"
              :topics="topics"
              :topic-ids="topicIds"
              :topic-picker-items="topicPickerItems"
              :matching-languages="matchingLanguages"
              :matching-topics="matchingTopics"
              :matching-topic-picker-items="matchingTopicPickerItems"
              :matching-evidence="matchingEvidence"
              :can-edit-matching="canEditMatching"
              :is-matching-override="isMatchingOverride"
              :saving="saving"
              @update:title="title = $event"
              @update:description="description = $event"
              @update:syllabus="syllabus = $event"
              @update:prerequisites="prerequisites = $event"
              @update:exam-required="examRequired = $event"
              @add-topic="addTopic"
              @remove-topic="removeTopic"
              @save-template="saveTemplateChanges"
              @update:matching-languages="matchingLanguages = $event"
              @update:matching-evidence="matchingEvidence = $event"
              @add-matching-topic="addMatchingTopic"
              @remove-matching-topic="removeMatchingTopic"
              @save-matching="saveMatching"
            />
          </template>

          <template #company>
            <CourseAdminCompanySection
              :company-id="companyId"
              :companies="companies"
              :fallback-organisation-name="course.organisations?.name ?? ''"
              :proposal="proposal"
              :proposal-loading="proposalLoading"
              :delivery-type="deliveryType"
              :language="language"
              :time-zone="timeZone"
              :venue="venue"
              :archived="archived"
              :can-edit-run-overrides="canEditRunOverrides"
              :saving="saving"
              :chat-protection="chatProtection"
              :chat-saving="chatSaving"
              @update:company-id="companyId = $event"
              @update:delivery-type="deliveryType = $event"
              @update:language="language = $event"
              @update:time-zone="timeZone = $event"
              @update:venue="venue = $event"
              @update:archived="archived = $event"
              @apply-proposal="applyCompanyProposal"
              @save-run="saveRunChanges"
              @toggle-chat-protection="toggleChatProtection"
            />
          </template>

          <template #delivery>
            <CourseDelivery v-if="activeTab === 'delivery'" :course="course" @reload="emit('saved')" />
          </template>

          <template #schedule>
            <CourseAdminScheduleSection
              :slots="slots"
              :time-zone="timeZone"
              :can-edit-run-overrides="canEditRunOverrides"
              :can-edit-linked-schedule="course.jobs.length === 1 && !course.archived_at"
              :saving="saving"
              @update:slots="slots = $event"
              @save-run="saveRunChanges"
              @edit-linked-schedule="emit('editLinkedSchedule', course)"
            />
          </template>

          <template #jobs>
            <AsyncState
              v-if="jobsLoading"
              state="loading"
              variant="cards"
              :count="Math.max(1, course.jobs.length)"
            />
            <UAlert
              v-else-if="!course.jobs.length"
              color="info"
              variant="subtle"
              description="Diesem Kurs ist noch kein Auftrag zugeordnet."
            />
            <div v-else class="grid gap-4">
              <UAlert
                v-if="jobsError"
                color="error"
                variant="subtle"
                role="alert"
                orientation="horizontal"
                :title="jobsError"
              >
                <template #actions>
                  <UButton
                    type="button"
                    color="neutral"
                    variant="outline"
                    size="sm"
                    label="Erneut versuchen"
                    @click="loadJobDetails(true)"
                  />
                </template>
              </UAlert>
              <UAlert
                color="info"
                variant="subtle"
                description="Honorar- und Preisänderungen nach erfolgter Rechnungsstellung unterliegen den Finanz- und Revisionssperren des Backends."
              />
              <UCard
                v-for="job in jobDetails"
                :key="job.id"
                :class="portalCardClass({ accent: 'peach' })"
                :ui="{ body: 'grid gap-3 p-4 sm:p-4' }"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <h3 class="font-display text-sm font-bold tracking-tight wrap-anywhere">{{ job.title }}</h3>
                  <UBadge
                    color="neutral"
                    variant="subtle"
                    :label="COURSE_ADMIN_JOB_STATUS_LABELS[job.status] ?? job.status"
                  />
                </div>
                <div class="flex flex-wrap items-center gap-2">
                  <UButton
                    v-if="canManageJobs && !course.archived_at"
                    type="button"
                    size="sm"
                    color="neutral"
                    variant="outline"
                    icon="i-lucide-pencil"
                    :disabled="jobActionBusy"
                    label="Auftrag bearbeiten"
                    @click="directEditTarget = { id: job.id, title: job.title }"
                  />
                  <UButton
                    v-if="canManageJobs && job.confirmed_count === 0 && job.status !== 'archived'"
                    type="button"
                    size="sm"
                    color="neutral"
                    variant="outline"
                    icon="i-lucide-archive"
                    :disabled="jobActionBusy"
                    label="Archivieren"
                    @click="archiveTarget = { id: job.id, title: job.title }"
                  />
                  <UButton
                    v-if="canDeleteJob"
                    type="button"
                    size="sm"
                    color="error"
                    variant="outline"
                    icon="i-lucide-trash-2"
                    :disabled="jobActionBusy"
                    label="Auftrag löschen"
                    @click="openDeleteJob(job)"
                  />
                </div>
                <JobStaffing :job="job" @changed="refreshJob(job.id)" />
                <JobCommission
                  v-if="!job.company_internal && !job.dispatch_only && canManageCommission && capabilities"
                  :job="job"
                  :internal="capabilities.edition === 'internal'"
                  @saved="refreshJob(job.id)"
                />
              </UCard>
            </div>
          </template>
        </UTabs>
      </div>
    </template>
  </UModal>
  <JobDirectEditDialog
    v-if="directEditTarget"
    :open="!!directEditTarget"
    :job-id="directEditTarget.id"
    :job-title="directEditTarget.title"
    @update:open="!$event && (directEditTarget = undefined)"
    @saved="onJobEdited"
  />
  <UModal
    :open="!!archiveTarget"
    title="Auftrag archivieren"
    :description="archiveTarget?.title"
    :dismissible="!jobActionBusy"
    :ui="{
      content: 'border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      footer: 'flex flex-wrap justify-end gap-2 bg-surface-muted/35',
    }"
    @update:open="!$event && !jobActionBusy && (archiveTarget = undefined)"
  >
    <template #body>
      <p class="text-sm">
        Der Auftrag „{{ archiveTarget?.title }}“ wird archiviert und aus der aktiven Auftragsbörse entfernt.
      </p>
    </template>
    <template #footer>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        :disabled="jobActionBusy"
        label="Abbrechen"
        @click="archiveTarget = undefined"
      />
      <UButton
        type="button"
        icon="i-lucide-archive"
        :disabled="jobActionBusy"
        :label="jobActionBusy ? 'Wird archiviert …' : 'Archivieren bestätigen'"
        @click="confirmArchiveJob"
      />
    </template>
  </UModal>
  <PermanentDeletionDialog
    v-if="deleteTarget && deletionCtx"
    :open="!!deleteTarget"
    :ctx="deletionCtx"
    kind="job"
    :target-id="deleteTarget.id"
    :target-label="deleteTarget.title"
    @update:open="!$event && (deleteTarget = undefined)"
    @deleted="onJobDeleted"
  />
</template>
