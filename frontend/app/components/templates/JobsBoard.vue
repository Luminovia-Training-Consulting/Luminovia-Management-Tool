<script setup lang="ts">
import { useToast } from '#imports'
import { computed, defineAsyncComponent, ref } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobAcceptance from '~/components/organisms/JobAcceptance.vue'
import JobBoardCard from '~/components/organisms/JobBoardCard.vue'
import JobOverview from '~/components/organisms/JobOverview.vue'
import JobSearchBar from '~/components/organisms/JobSearchBar.vue'
import JobsBoardArchiveModal from '~/components/organisms/JobsBoardArchiveModal.vue'
import JobsBoardFilesDisclosure from '~/components/organisms/JobsBoardFilesDisclosure.vue'
import JobsBoardInspectorHeader from '~/components/organisms/JobsBoardInspectorHeader.vue'
import JobsBoardToolbar from '~/components/organisms/JobsBoardToolbar.vue'
import { useJobsBoard } from '~/composables/jobs/useJobsBoard'
import { invalidateDomainQueries } from '~/lib/query-client'
import { portalCardClass } from '~/lib/tones'

const JobReplacementPanel = defineAsyncComponent(
  () => import('~/components/organisms/JobReplacementPanel.vue'),
)
const CompanyLecturerDecisionsList = defineAsyncComponent(
  () => import('~/components/organisms/CompanyLecturerDecisionsList.vue'),
)
const JobBriefing = defineAsyncComponent(() => import('~/components/templates/JobBriefing.vue'))
const JobCommission = defineAsyncComponent(() => import('~/components/templates/JobCommission.vue'))
const JobCreateModal = defineAsyncComponent(() => import('~/components/templates/JobCreateModal.vue'))
const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const JobLinks = defineAsyncComponent(() => import('~/components/templates/JobLinks.vue'))
const JobPublication = defineAsyncComponent(() => import('~/components/templates/JobPublication.vue'))
const JobRequirements = defineAsyncComponent(() => import('~/components/templates/JobRequirements.vue'))
const JobsPersonalHub = defineAsyncComponent(() => import('~/components/templates/JobsPersonalHub.vue'))
const JobSickDay = defineAsyncComponent(() => import('~/components/templates/JobSickDay.vue'))
const JobStaffing = defineAsyncComponent(() => import('~/components/templates/JobStaffing.vue'))
const JobViews = defineAsyncComponent(() => import('~/components/templates/JobViews.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const {
  permissions,
  capabilities,
  selected,
  inspectorOpen,
  search,
  history,
  filters,
  invalidRange,
  displayedItems,
  cursor,
  loading,
  refreshing,
  failure,
  detail,
  detailError,
  refresh,
  review,
  reviewError,
  agreed,
  busy,
  notice,
  select,
  load,
  restore,
  reload,
  staffingChanged,
  released,
  resetFilters,
  toggleHistory,
  accept,
  personalHubOpen,
  openFromHub,
  highlightedSubstitutionId,
  highlightedOffer,
  clearHighlightedSubstitution,
  replacementsOpen,
  replacementData,
  replacementState,
  replacementError,
  replacementAlert,
  replacementBusy,
  replacementNotice,
  replacementCandidates,
  candidatesBusy,
  candidatesSearched,
  toggleReplacements,
  refreshReplacements,
  lookupCandidates,
  submitReplacementRequest,
  acceptReplacement,
  withdrawReplacement,
  waitlist,
  waitlistBusy,
  waitlistNotice,
  joinWaitlist,
  leaveWaitlist,
  bookmarkedIds,
  onlyBookmarked,
  toggleBookmark,
  offerDelivery,
  offerDeliveryLoading,
  offerDeliveryError,
  loadOfferDelivery,
  editOpen,
  archiveOpen,
  archiving,
  archiveError,
  deletionOpen,
  deletionCtx,
  canDeleteJob,
  canEditJob,
  canArchiveJob,
  showAcceptanceAside,
  duplicating,
  duplicateNotice,
  duplicateError,
  onJobEdited,
  confirmArchiveJob,
  duplicateCurrentJob,
  onJobDeleted,
  isCompanyViewer,
  decisionStateFor,
  loadDecisions,
  submitDecision,
  undoRejection,
  filesOpen,
  jobFiles,
  filesLoading,
  filesError,
  filesNotice,
  uploadScope,
  uploadFile,
  uploadBusy,
  toggleJobFiles,
  downloadJobFile,
  selectUploadFile,
  submitJobFile,
  exportJobsCsv,
} = useJobsBoard()

const toast = useToast()
const createOpen = ref(false)
const canCreateJob = computed(() => permissions.value.includes('jobs.manage'))

function onJobCreated() {
  toast.add({ title: 'Auftrag erstellt.', color: 'success' })
  invalidateDomainQueries('orders:', 'agenda', 'dashboard', 'cq:', 'course-')
  void load()
}

function reloadAfterMutation() {
  invalidateDomainQueries('orders:', 'agenda', 'dashboard', 'cq:', 'course-')
  reload()
}
</script>

<template>
  <div class="grid min-w-0 gap-6">
    <section v-show="!inspectorOpen" class="grid min-w-0 gap-5" aria-label="Auftragsübersicht">
      <JobSearchBar
        v-model:search="search"
        v-model:filters="filters"
        :history="history"
        :invalid="invalidRange"
        @submit="load()"
        @toggle-history="toggleHistory"
        @reset="resetFilters"
      />
      <JobViews
        v-model="filters"
        :invalid="invalidRange"
        :search="search"
        :history="history"
        @apply="restore"
      />
      <JobsBoardToolbar
        :bookmarked-count="bookmarkedIds.size"
        :only-bookmarked="onlyBookmarked"
        :has-items="!!displayedItems.length"
        :is-internal="capabilities?.edition === 'internal'"
        :can-create="canCreateJob"
        @create="createOpen = true"
        @toggle-bookmarked="onlyBookmarked = !onlyBookmarked"
        @export-csv="exportJobsCsv"
        @open-hub="personalHubOpen = true"
      />
      <UAlert
        v-if="highlightedSubstitutionId && replacementsOpen"
        color="info"
        variant="subtle"
        role="status"
        :title="
          highlightedOffer
            ? `Vertretung ausgewählt: ${highlightedOffer.title}`
            : 'Ausgewählte Vertretung wird geladen'
        "
        :description="
          highlightedOffer
            ? highlightedOffer.reason || `ID: ${highlightedOffer.id}`
            : replacementData
              ? `Kein offener Eintrag für ${highlightedSubstitutionId} gefunden.`
              : undefined
        "
      >
        <template #actions>
          <UButton
            v-if="highlightedOffer"
            color="primary"
            variant="soft"
            size="sm"
            class="rounded-full"
            @click="select(highlightedOffer.job_id)"
          >
            Auftrag öffnen
          </UButton>
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            class="rounded-full"
            @click="clearHighlightedSubstitution"
          >
            Ausblenden
          </UButton>
        </template>
      </UAlert>
      <JobReplacementPanel
        :open="replacementsOpen"
        :offers="replacementData?.offers ?? []"
        :assignments="replacementData?.assignments ?? []"
        :candidates="replacementCandidates"
        :candidates-busy="candidatesBusy"
        :candidates-searched="candidatesSearched"
        :state="replacementState"
        :loaded="!!replacementData"
        :busy="replacementBusy"
        :notice="replacementNotice"
        :error="replacementError || replacementAlert"
        @toggle="toggleReplacements"
        @retry="refreshReplacements"
        @refresh="refreshReplacements"
        @search-candidates="lookupCandidates"
        @request="submitReplacementRequest"
        @claim="acceptReplacement"
        @cancel="withdrawReplacement"
      />
      <JobBoardCard
        :history="history"
        :items="displayedItems"
        :selected="selected"
        :loading="loading"
        :refreshing="refreshing"
        :failure="failure"
        :cursor="onlyBookmarked ? null : cursor"
        :bookmarked-ids="bookmarkedIds"
        show-bookmarks
        @select="select"
        @retry="load()"
        @load-more="load(true)"
        @toggle-bookmark="toggleBookmark"
      />
    </section>
    <article
      v-if="inspectorOpen"
      class="mx-auto grid w-full max-w-6xl min-w-0 gap-5"
      :aria-label="detail?.title || 'Auftragsdetails'"
    >
      <JobsBoardInspectorHeader
        :detail="detail"
        :can-manage="permissions.includes('jobs.manage')"
        :can-edit="canEditJob"
        :can-archive="canArchiveJob"
        :can-delete="canDeleteJob && !!deletionCtx"
        :duplicating="duplicating"
        :archiving="archiving"
        :duplicate-notice="duplicateNotice"
        :duplicate-error="duplicateError"
        @back="select()"
        @edit="editOpen = true"
        @duplicate="duplicateCurrentJob"
        @archive="archiveOpen = true"
        @delete="deletionOpen = true"
      />
      <template v-if="detail">
        <JobDirectEditDialog
          v-if="editOpen"
          :open="editOpen"
          :job-id="detail.id"
          :job-title="detail.title"
          :company-internal="detail.company_internal"
          @update:open="editOpen = $event"
          @saved="onJobEdited"
        />
        <JobsBoardArchiveModal
          :open="archiveOpen"
          :title="detail.title"
          :archiving="archiving"
          :error="archiveError"
          @close="archiveOpen = false"
          @confirm="confirmArchiveJob"
        />
        <PermanentDeletionDialog
          v-if="deletionOpen && deletionCtx"
          :open="deletionOpen"
          :ctx="deletionCtx"
          kind="job"
          :target-id="detail.id"
          :target-label="detail.title || 'Auftrag'"
          @update:open="deletionOpen = $event"
          @deleted="onJobDeleted"
        />
        <div
          :class="
            showAcceptanceAside
              ? 'grid min-w-0 items-start gap-5 xl:grid-cols-[minmax(0,1fr)_minmax(18rem,22rem)]'
              : 'grid min-w-0 items-start gap-5'
          "
        >
          <JobOverview
            :class="showAcceptanceAside ? 'xl:col-start-1' : undefined"
            :job="detail"
            :allocation="review?.state === 'accepted' ? review.allocation : undefined"
            :verified="!!review || !!detail.dispatch_only"
            :delivery="offerDelivery"
            :delivery-loading="offerDeliveryLoading"
            :delivery-error="offerDeliveryError"
            @load-delivery="loadOfferDelivery(detail.id)"
          />
          <aside
            v-if="showAcceptanceAside"
            class="grid min-w-0 gap-5 xl:sticky xl:top-24 xl:col-start-2 xl:row-span-2 xl:row-start-1 xl:max-h-[calc(100dvh-7rem)] xl:overflow-y-auto"
            aria-label="Annahme"
          >
            <JobAcceptance
              v-if="review"
              v-model="agreed"
              :version="detail.terms_version"
              :review="review"
              :notice="notice"
              :busy="busy"
              :waitlist="waitlist"
              :waitlist-busy="waitlistBusy"
              :waitlist-notice="waitlistNotice"
              @accept="accept"
              @retry="refresh++"
              @join-waitlist="joinWaitlist"
              @leave-waitlist="leaveWaitlist"
            />
            <AsyncState v-else :state="reviewError ?? 'loading'" @retry="refresh++" />
          </aside>
          <UCard
            :class="[
              portalCardClass({ accent: 'slate' }),
              'min-w-0 rounded-2xl',
              showAcceptanceAside && 'xl:col-start-1',
            ]"
            :ui="{ body: 'grid min-w-0 gap-3' }"
            aria-label="Weitere Bereiche"
          >
            <h3 class="font-display text-lg font-bold tracking-tight">Weitere Bereiche</h3>
            <JobStaffing :key="detail.id" :job="detail" @changed="staffingChanged" />
            <template v-if="!detail.dispatch_only">
              <CompanyLecturerDecisionsList
                v-if="isCompanyViewer"
                :key="detail.id"
                :decisions="decisionStateFor(detail.id).decisions"
                :rejected="decisionStateFor(detail.id).rejected"
                :loading="decisionStateFor(detail.id).loading"
                :busy="decisionStateFor(detail.id).busy"
                :error="decisionStateFor(detail.id).error"
                :notice="decisionStateFor(detail.id).notice"
                :can-block="true"
                @load="loadDecisions(detail.id)"
                @decide="
                  (claimId, decision, options) =>
                    detail && submitDecision(detail.id, claimId, decision, options)
                "
                @release="(claimId) => detail && undoRejection(detail.id, claimId)"
              />
              <JobsBoardFilesDisclosure
                :open="filesOpen"
                :files="jobFiles"
                :loading="filesLoading"
                :error="filesError"
                :notice="filesNotice"
                :can-manage="permissions.includes('jobs.manage')"
                :upload-scope="uploadScope"
                :upload-file="uploadFile"
                :upload-busy="uploadBusy"
                @toggle="toggleJobFiles"
                @download="downloadJobFile"
                @update-upload-scope="uploadScope = $event"
                @select-file="selectUploadFile"
                @upload="submitJobFile(detail.id)"
              />
              <JobCommission
                v-if="
                  !detail.company_internal &&
                  (permissions.includes('jobs.manage') ||
                    permissions.includes('finance.gross.read') ||
                    permissions.includes('courses.manage')) &&
                  capabilities
                "
                :key="detail.id"
                :job="detail"
                :internal="capabilities.edition === 'internal'"
                @saved="reloadAfterMutation"
              />
              <JobLinks :key="detail.id" :job="detail.id" :lms="capabilities?.lms === true" />
              <JobRequirements
                v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
                :key="detail.id"
                :job="detail.id"
              />
              <JobBriefing :key="detail.id" :job="detail" />
              <JobPublication
                v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
                :key="detail.id"
                :job="detail.id"
                @changed="reloadAfterMutation"
              />
              <template v-if="review?.state === 'accepted' && review.allocation">
                <UButton
                  :to="{ path: '/changes', query: { claim: review.allocation.id } }"
                  color="neutral"
                  variant="outline"
                  class="justify-self-start rounded-full"
                >
                  Änderungen anfragen
                </UButton>
                <JobSickDay :assignment="review.allocation" :zone="detail.time_zone" @released="released" />
              </template>
            </template>
          </UCard>
        </div>
      </template>
      <AsyncState
        v-else
        :state="detailError ?? 'loading'"
        :message="selected ? undefined : 'Der Auftragslink ist ungültig.'"
        @retry="refresh++"
      />
    </article>
    <UModal
      v-if="capabilities?.edition === 'internal'"
      v-model:open="personalHubOpen"
      title="Empfehlungen, Favoriten & Warteliste"
      description="Passende offene Aufträge, deine gespeicherten Favoriten und aktive Wartelisteneinträge."
      :ui="{ content: 'w-[min(48rem,calc(100%-2rem))] sm:max-w-none' }"
    >
      <template #body>
        <JobsPersonalHub v-if="personalHubOpen" @select="openFromHub" />
      </template>
    </UModal>
    <JobCreateModal v-if="createOpen && canCreateJob" v-model:open="createOpen" @created="onJobCreated" />
  </div>
</template>
