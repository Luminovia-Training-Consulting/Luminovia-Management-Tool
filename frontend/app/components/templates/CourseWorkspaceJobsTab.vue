<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseOrderRow from '~/components/molecules/CourseOrderRow.vue'
import type { CourseJobDecisionState } from '~/composables/courses/useCourseWorkspaceDecisions'
import type { CourseJobStaffingState } from '~/composables/courses/useCourseWorkspaceJobs'
import type { CourseDetail, CourseOrder, PriceView } from '~/lib/course-library'

const JobPublishDraft = defineAsyncComponent(() => import('~/components/templates/JobPublishDraft.vue'))
const JobStaffing = defineAsyncComponent(() => import('~/components/templates/JobStaffing.vue'))
const JobCommission = defineAsyncComponent(() => import('~/components/templates/JobCommission.vue'))
const CompanyLecturerDecisionsList = defineAsyncComponent(
  () => import('~/components/organisms/CompanyLecturerDecisionsList.vue'),
)

export interface CourseWorkspaceOrderRow {
  job: CourseOrder
  staffing: CourseJobStaffingState
  decisions: CourseJobDecisionState
}

defineProps<{
  course: CourseDetail
  orderRows: CourseWorkspaceOrderRow[]
  actorId?: string
  showPrices: boolean
  price?: PriceView
  manageOrders: boolean
  canCreateJob: boolean
  canDeleteJob: boolean
  canManageCommission: boolean
  isCompanyViewer: boolean
  internalEdition: boolean
  hasCapabilities: boolean
  actionBusy: boolean
  actionNotice: string
  actionError: string
}>()

const emit = defineEmits<{
  create: []
  reload: []
  priceRequest: [id: string]
  edit: [job: CourseOrder]
  archive: [job: CourseOrder]
  delete: [job: CourseOrder]
  toggleStaffing: [jobId: string, open: boolean]
  retryStaffing: [jobId: string]
  staffingChanged: [jobId: string]
  loadDecisions: [jobId: string]
  decide: [
    jobId: string,
    claimId: string,
    decision: 'accepted' | 'rejected',
    options?: { block: boolean; lecturerId: string; lecturerName: string },
  ]
  releaseDecision: [jobId: string, claimId: string]
}>()
</script>

<template>
  <div class="grid gap-3">
    <div v-if="canCreateJob" class="flex justify-end">
      <UButton
        color="primary"
        variant="soft"
        size="sm"
        icon="i-lucide-plus"
        class="rounded-full"
        @click="emit('create')"
      >
        Auftrag erstellen
      </UButton>
    </div>
    <UAlert v-if="actionNotice" color="success" variant="soft" role="status" :description="actionNotice" />
    <UAlert v-if="actionError" color="error" variant="soft" role="alert" :description="actionError" />
    <ul v-if="orderRows.length" class="space-y-2">
      <CourseOrderRow
        v-for="entry in orderRows"
        :key="entry.job.id"
        :order="entry.job"
        :actor="actorId"
        :show-prices="showPrices"
        :price="price?.job === entry.job.id ? price : undefined"
        :can-open-job="!isCompanyViewer"
        :can-edit="manageOrders && !course.archived_at"
        :can-archive="
          manageOrders && entry.job.status !== 'archived' && (entry.job.job_claims?.length ?? 0) === 0
        "
        :can-delete="canDeleteJob"
        :action-busy="actionBusy"
        @price-request="emit('priceRequest', $event)"
        @edit="emit('edit', entry.job)"
        @archive="emit('archive', entry.job)"
        @delete="emit('delete', entry.job)"
      >
        <JobPublishDraft
          v-if="
            manageOrders &&
            !course.archived_at &&
            (entry.job.status === 'draft' || entry.job.status === 'published')
          "
          :job-id="entry.job.id"
          :published="entry.job.status === 'published'"
          @changed="emit('reload')"
        />
        <PortalDisclosure
          v-if="manageOrders"
          :open="entry.staffing.open"
          label="Besetzung, Zuweisung & Preise verwalten"
          content-class="space-y-3"
          @toggle="(open) => emit('toggleStaffing', entry.job.id, open)"
        >
          <template v-if="entry.staffing.open">
            <AsyncState v-if="entry.staffing.loading" state="loading" variant="detail" :count="2" />
            <AsyncState
              v-else-if="entry.staffing.error"
              :state="entry.staffing.failure ?? 'unavailable'"
              :message="entry.staffing.error"
              @retry="emit('retryStaffing', entry.job.id)"
            />
            <template v-else-if="entry.staffing.detail">
              <JobStaffing
                :key="entry.job.id"
                :job="entry.staffing.detail"
                @changed="emit('staffingChanged', entry.job.id)"
              />
              <JobCommission
                v-if="
                  !entry.job.company_internal &&
                  !entry.staffing.detail.dispatch_only &&
                  canManageCommission &&
                  hasCapabilities
                "
                :key="'commission-' + entry.job.id"
                :job="entry.staffing.detail"
                :internal="internalEdition"
                @saved="emit('staffingChanged', entry.job.id)"
              />
            </template>
            <div class="flex flex-wrap gap-2">
              <UButton
                size="sm"
                :to="{ path: '/jobs', query: { job: entry.job.id } }"
                color="neutral"
                variant="outline"
                class="rounded-full"
              >
                Im Auftragsbereich öffnen
              </UButton>
              <UButton
                size="sm"
                :to="{ path: '/job-board', query: { job: entry.job.id } }"
                color="neutral"
                variant="outline"
                class="rounded-full"
              >
                Auf dem Job-Board öffnen
              </UButton>
            </div>
          </template>
        </PortalDisclosure>
        <CompanyLecturerDecisionsList
          v-if="isCompanyViewer"
          :decisions="entry.decisions.decisions"
          :rejected="entry.decisions.rejected"
          :loading="entry.decisions.loading"
          :busy="entry.decisions.busy"
          :error="entry.decisions.error"
          :notice="entry.decisions.notice"
          :can-block="Boolean(course.organisation_id)"
          @load="emit('loadDecisions', entry.job.id)"
          @decide="(claimId, decision, options) => emit('decide', entry.job.id, claimId, decision, options)"
          @release="(claimId) => emit('releaseDecision', entry.job.id, claimId)"
        />
      </CourseOrderRow>
    </ul>
    <AsyncState v-else state="empty" message="Keine sichtbaren Aufträge für diese Durchführung." />
  </div>
</template>
