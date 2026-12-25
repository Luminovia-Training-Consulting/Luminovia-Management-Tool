<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import CourseSchedule from '~/components/molecules/CourseSchedule.vue'
import CourseOverview from '~/components/organisms/CourseOverview.vue'
import CourseWorkspaceMaterialsFallback from '~/components/organisms/CourseWorkspaceMaterialsFallback.vue'
import CourseWorkspaceDialogs from '~/components/templates/CourseWorkspaceDialogs.vue'
import CourseWorkspaceJobsTab from '~/components/templates/CourseWorkspaceJobsTab.vue'
import { useCourseWorkspaceDecisions } from '~/composables/courses/useCourseWorkspaceDecisions'
import { useCourseWorkspaceFiles } from '~/composables/courses/useCourseWorkspaceFiles'
import { useCourseWorkspaceJobs } from '~/composables/courses/useCourseWorkspaceJobs'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import type { CourseDetail, PriceView } from '~/lib/course-library'
import {
  buildCourseWorkspaceTabs,
  courseWorkspaceAllowedSections,
  courseWorkspaceLmsTabs,
} from '~/lib/course-workspace-tabs'
import { hasJobStaffRole } from '../../../shared/auth/internal-capabilities'

const CourseDelivery = defineAsyncComponent(() => import('~/components/templates/CourseDelivery.vue'))
const CourseRoom = defineAsyncComponent(() => import('~/components/templates/CourseRoom.vue'))
const CourseLtiTools = defineAsyncComponent(() => import('~/components/templates/CourseLtiTools.vue'))
const CourseSeriesRevision = defineAsyncComponent(
  () => import('~/components/templates/CourseSeriesRevision.vue'),
)
const FileTransfer = defineAsyncComponent(() => import('~/components/templates/FileTransfer.vue'))
const JobCreateModal = defineAsyncComponent(() => import('~/components/templates/JobCreateModal.vue'))
const CourseWeightedGradebook = defineAsyncComponent(
  () => import('~/components/templates/CourseWeightedGradebook.vue'),
)
const CourseCompletionPolicyPanel = defineAsyncComponent(
  () => import('~/components/templates/CourseCompletionPolicyPanel.vue'),
)
const CourseEvaluationsPanel = defineAsyncComponent(
  () => import('~/components/templates/CourseEvaluationsPanel.vue'),
)

const props = defineProps<{
  course: CourseDetail
  manageOrders: boolean
  showPrices: boolean
  price?: PriceView
}>()
const emit = defineEmits<{ priceRequest: [id: string]; reload: [] }>()

const route = useRoute()
const router = useRouter()
const { permissions, session } = usePortalAuth()
const { roles, loaded: rolesLoaded } = useSessionRoles(() => false)
const { capabilities } = useInstallation()

const lmsAvailable = computed(
  () => !capabilities.value || capabilities.value.academy || capabilities.value.lms,
)
const requestedSection = computed(() => {
  if (
    typeof route.query.section === 'string' &&
    (courseWorkspaceAllowedSections as readonly string[]).includes(route.query.section)
  ) {
    return route.query.section
  }
  if (typeof route.query.assignment === 'string' && route.query.assignment) return 'assignments'
  return 'overview'
})
const section = computed({
  get: () =>
    !lmsAvailable.value && courseWorkspaceLmsTabs.includes(requestedSection.value)
      ? 'overview'
      : requestedSection.value,
  set(value: string | number) {
    const next = String(value)
    void router.replace({
      query: {
        ...route.query,
        section: next === 'overview' ? undefined : next,
        ...(next !== 'assignments' ? { assignment: undefined } : {}),
      },
    })
  },
})

const isCompanyViewer = computed(
  () =>
    Boolean(props.course.organisation_id) &&
    !props.manageOrders &&
    rolesLoaded.value &&
    roles.value.includes('client') &&
    !hasJobStaffRole(roles.value),
)
const isTeachingRole = computed(() =>
  roles.value.some((role) => role === 'lecturer' || role === 'senior_lecturer'),
)
const emptySelection: ReadonlySet<string> = new Set()

const files = useCourseWorkspaceFiles(() => props.course)
function onMaterialSaved() {
  files.onMaterialSaved()
  // useCourseWorkspaceFiles().loadJobFiles() clears filesNotice synchronously before awaiting.
  files.filesNotice.value = 'Datei hochgeladen.'
}
const jobs = useCourseWorkspaceJobs(
  () => props.course,
  () => props.manageOrders,
  section,
  () => emit('reload'),
)
const decisions = useCourseWorkspaceDecisions(
  () => props.course,
  jobs.invalidateCourseAndJobCaches,
  () => emit('reload'),
)

function resetAll() {
  decisions.resetDecisions()
  jobs.resetStaffing()
  files.resetFiles()
  jobs.resetJobActions()
}
watch([() => props.course.id, () => session.value?.user.id], resetAll)
onScopeDispose(resetAll)

watch(
  [section, lmsAvailable, files.fileJobId, () => props.course.id, () => session.value?.user.id],
  ([currentSection, hasLms, jobId]) => {
    if (currentSection === 'materials' && !hasLms && !props.course.archived_at && jobId) {
      void files.loadJobFiles()
    }
  },
  { immediate: true },
)

const orderRows = computed(() =>
  props.course.jobs.map((job) => ({
    job,
    staffing: jobs.staffingStateFor(job.id),
    decisions: decisions.stateFor(job.id),
  })),
)
const tabs = computed(() =>
  buildCourseWorkspaceTabs(props.course.course_sessions.length, props.course.jobs.length, lmsAvailable.value),
)
const roomCompanyProp = computed(
  () => Boolean(props.course.organisation_id) || (!props.manageOrders && !isCompanyViewer.value),
)
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <UTabs
      v-model="section"
      :items="tabs"
      aria-label="Kursbereich"
      activation-mode="manual"
      class="grid min-w-0 gap-4 text-sm"
      :ui="{
        list: 'grid w-full grid-cols-2 gap-1.5 rounded-2xl border border-hairline bg-surface-muted/80 p-1.5 max-sm:flex max-sm:flex-nowrap max-sm:overflow-x-auto sm:grid-cols-3 lg:grid-cols-5',
        trigger: 'min-h-10 shrink-0 whitespace-nowrap rounded-xl px-2.5 text-xs font-semibold',
      }"
    >
      <template #overview>
        <CourseOverview
          :course="course"
          :can-open-job="!isCompanyViewer"
          :fee-summary="jobs.feeSummary.value"
          @open-jobs="section = 'jobs'"
          @open-reviews="void router.push('/my-reviews')"
        />
      </template>
      <template #delivery>
        <CourseDelivery v-if="section === 'delivery'" :course="course" @reload="$emit('reload')" />
      </template>
      <template #dates>
        <CourseSchedule
          :run="course.id"
          :sessions="course.course_sessions"
          :zone="course.time_zone"
          :visible="course.published && !course.archived_at"
        />
        <CourseSeriesRevision
          v-if="!course.archived_at && permissions.includes('courses.manage')"
          :run="course.id"
          @changed="$emit('reload')"
        />
      </template>
      <template #jobs>
        <CourseWorkspaceJobsTab
          :course="course"
          :order-rows="orderRows"
          :actor-id="session?.user.id"
          :show-prices="showPrices"
          :price="price"
          :manage-orders="manageOrders"
          :can-create-job="permissions.includes('jobs.manage') && !course.archived_at"
          :can-delete-job="jobs.canDeleteJob.value"
          :can-manage-commission="jobs.canManageCommission.value"
          :is-company-viewer="isCompanyViewer"
          :internal-edition="capabilities?.edition === 'internal'"
          :has-capabilities="Boolean(capabilities)"
          :action-busy="jobs.jobActionBusy.value"
          :action-notice="jobs.jobActionNotice.value"
          :action-error="jobs.jobActionError.value"
          @create="jobs.createJobOpen.value = true"
          @reload="$emit('reload')"
          @price-request="$emit('priceRequest', $event)"
          @edit="jobs.openDirectEdit"
          @archive="jobs.archiveTarget.value = $event"
          @delete="jobs.openDeleteJob"
          @toggle-staffing="jobs.toggleStaffing"
          @retry-staffing="(jobId) => jobs.loadJobDetail(jobId, true)"
          @staffing-changed="jobs.onStaffingChanged"
          @load-decisions="decisions.loadDecisions"
          @decide="decisions.submitDecision"
          @release-decision="decisions.undoRejection"
        />
      </template>
      <template #materials>
        <UAlert
          v-if="section === 'materials' && course.archived_at"
          color="info"
          variant="soft"
          role="status"
          description="Für archivierte Kurse ist dieser Bereich geschlossen."
        />
        <CourseWorkspaceMaterialsFallback
          v-else-if="section === 'materials' && !lmsAvailable"
          v-model:file-job-id="files.fileJobId.value"
          v-model:upload-open="files.uploadOpen.value"
          :has-jobs="Boolean(course.jobs.length)"
          :multiple-jobs="course.jobs.length > 1"
          :file-job-items="files.fileJobItems.value"
          :job-files="files.jobFiles.value"
          :loading="files.filesLoading.value"
          :notice="files.filesNotice.value"
          :error="files.filesError.value"
          :empty-selection="emptySelection"
          @inspect="files.downloadJobFile"
          @toggle-upload="(open) => open && files.ensureFileContext()"
        >
          <template #upload>
            <FileTransfer
              v-if="files.uploadOpen.value && files.fileCtx.value"
              :ctx="files.fileCtx.value"
              :teaching="isTeachingRole"
              @saved="onMaterialSaved"
            />
          </template>
        </CourseWorkspaceMaterialsFallback>
        <div v-else-if="section === 'materials'" class="grid min-w-0 gap-4">
          <CourseRoom
            :teaching="false"
            section="materials"
            :zone="course.time_zone"
            :run="course.id"
            :installation="capabilities ?? undefined"
            :company="roomCompanyProp"
          />
          <div class="flex flex-wrap gap-2">
            <UButton
              to="/files"
              color="neutral"
              variant="outline"
              icon="i-lucide-folder-open"
              class="rounded-full"
              >Dateien &amp; Kursunterlagen öffnen</UButton
            >
          </div>
        </div>
      </template>
      <template #teaching>
        <UAlert
          v-if="section === 'teaching' && course.archived_at"
          color="info"
          variant="soft"
          role="status"
          description="Für archivierte Kurse ist dieser Bereich geschlossen."
        />
        <CourseRoom
          v-else-if="section === 'teaching'"
          :teaching="true"
          section="teaching"
          :zone="course.time_zone"
          :run="course.id"
          :installation="capabilities ?? undefined"
          :company="roomCompanyProp"
        />
      </template>
      <template #assignments>
        <UAlert
          v-if="section === 'assignments' && course.archived_at"
          color="info"
          variant="soft"
          role="status"
          description="Für archivierte Kurse ist dieser Bereich geschlossen."
        />
        <CourseRoom
          v-else-if="section === 'assignments'"
          :teaching="false"
          section="assignments"
          :zone="course.time_zone"
          :run="course.id"
          :installation="capabilities ?? undefined"
          :company="roomCompanyProp"
        />
      </template>
      <template #submissions>
        <UAlert
          v-if="section === 'submissions' && course.archived_at"
          color="info"
          variant="soft"
          role="status"
          description="Für archivierte Kurse ist dieser Bereich geschlossen."
        />
        <CourseRoom
          v-else-if="section === 'submissions'"
          :teaching="false"
          section="submissions"
          :zone="course.time_zone"
          :run="course.id"
          :installation="capabilities ?? undefined"
          :company="roomCompanyProp"
        />
      </template>
      <template #exams>
        <UAlert
          v-if="section === 'exams' && course.archived_at"
          color="info"
          variant="soft"
          role="status"
          description="Für archivierte Kurse ist dieser Bereich geschlossen."
        />
        <CourseRoom
          v-else-if="section === 'exams'"
          :teaching="false"
          section="exams"
          :zone="course.time_zone"
          :run="course.id"
          :installation="capabilities ?? undefined"
          :company="roomCompanyProp"
        />
      </template>
      <template #enrolments>
        <UAlert
          v-if="section === 'enrolments' && course.archived_at"
          color="info"
          variant="soft"
          role="status"
          description="Für archivierte Kurse ist dieser Bereich geschlossen."
        />
        <CourseRoom
          v-else-if="section === 'enrolments'"
          :teaching="false"
          section="enrolments"
          :zone="course.time_zone"
          :run="course.id"
          :installation="capabilities ?? undefined"
          :company="roomCompanyProp"
        />
      </template>
      <template #gradebook>
        <CourseWeightedGradebook
          v-if="section === 'gradebook'"
          :run="course.id"
          :read-only="Boolean(course.archived_at)"
        />
      </template>
      <template #completion>
        <CourseCompletionPolicyPanel
          v-if="section === 'completion'"
          :run="course.id"
          :academy="Boolean(capabilities?.academy)"
          :read-only="Boolean(course.archived_at)"
          @changed="$emit('reload')"
        />
      </template>
      <template #evaluations>
        <CourseEvaluationsPanel v-if="section === 'evaluations'" :run="course.id" />
      </template>
      <template #lti
        ><CourseLtiTools v-if="section === 'lti'" :run="course.id" :read-only="Boolean(course.archived_at)"
      /></template>
    </UTabs>
    <CourseWorkspaceDialogs
      :direct-edit-target="jobs.directEditTarget.value"
      :archive-target="jobs.archiveTarget.value"
      :delete-target="jobs.deleteTarget.value"
      :deletion-ctx="jobs.deletionCtx.value"
      :job-action-busy="jobs.jobActionBusy.value"
      @close-edit="jobs.directEditTarget.value = undefined"
      @job-edited="jobs.onJobEdited"
      @close-archive="jobs.archiveTarget.value = undefined"
      @confirm-archive="jobs.confirmArchiveJob"
      @close-delete="jobs.deleteTarget.value = undefined"
      @job-deleted="jobs.onJobDeleted"
    />
    <JobCreateModal
      v-if="jobs.createJobOpen.value"
      v-model:open="jobs.createJobOpen.value"
      :course-run-id="course.id"
      @created="jobs.onJobCreated"
    />
  </div>
</template>
