<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import AsyncState from '~/components/molecules/AsyncState.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import JobAcceptance from '~/components/organisms/JobAcceptance.vue'
import JobBoardCard from '~/components/organisms/JobBoardCard.vue'
import JobOverview from '~/components/organisms/JobOverview.vue'
const JobReplacementPanel = defineAsyncComponent(
  () => import('~/components/organisms/JobReplacementPanel.vue'),
)
import JobSearchBar from '~/components/organisms/JobSearchBar.vue'
import JobBriefing from '~/components/templates/JobBriefing.vue'
import JobCommission from '~/components/templates/JobCommission.vue'
import JobLinks from '~/components/templates/JobLinks.vue'
import JobPublication from '~/components/templates/JobPublication.vue'
import JobRequirements from '~/components/templates/JobRequirements.vue'
import JobSickDay from '~/components/templates/JobSickDay.vue'
import JobStaffing from '~/components/templates/JobStaffing.vue'
import JobViews from '~/components/templates/JobViews.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { useJobsBoard } from '~/composables/useJobsBoard'
import { useScopedAction } from '~/composables/useScopedAction'
import {
  cancelReplacement,
  claimReplacement,
  loadReplacementBoard,
  openReplacement,
  replacementClaimMessage,
  searchReplacementCandidates,
  type ReplacementCandidate,
  type ReplacementOffer,
  type ReplacementRequestInput,
} from '~/lib/job-replacements'
import { jobStatus } from '~/lib/jobs'

const route = useRoute()
const router = useRouter()
const replacementsOpen = ref(route.query.view === 'replacements')
const replacementNotice = ref('')
const replacementAlert = ref('')
const replacementCandidates = shallowRef<ReplacementCandidate[]>([])
const candidatesBusy = ref(false)
const candidatesSearched = ref(false)

watch(
  () => route.query.view,
  (value) => {
    if (value === 'replacements') replacementsOpen.value = true
  },
)

const {
  data: replacementData,
  state: replacementState,
  error: replacementError,
  busy: replacementBusy,
  retry: replacementRetry,
  run: runReplacement,
} = useScopedAction(
  () => (replacementsOpen.value ? 'replacements' : undefined),
  (rpc) => loadReplacementBoard(rpc),
)

function toggleReplacements(open: boolean) {
  replacementsOpen.value = open
  replacementNotice.value = ''
  replacementAlert.value = ''
  if (!open) {
    replacementCandidates.value = []
    candidatesSearched.value = false
  }
  const nextView = open ? 'replacements' : undefined
  if (route.query.view !== nextView) {
    void router.replace({ query: { ...route.query, view: nextView } })
  }
}

function refreshReplacements() {
  replacementNotice.value = ''
  replacementAlert.value = ''
  replacementRetry.value++
}

function lookupCandidates(claimId: string, term: string) {
  if (candidatesBusy.value) return
  candidatesBusy.value = true
  candidatesSearched.value = false
  replacementAlert.value = ''
  replacementCandidates.value = []
  void runReplacement(
    (rpc) => searchReplacementCandidates(rpc, claimId, term),
    (rows) => {
      replacementCandidates.value = rows
      candidatesSearched.value = true
    },
  ).finally(() => {
    candidatesBusy.value = false
  })
}

function submitReplacementRequest(payload: ReplacementRequestInput) {
  replacementNotice.value = ''
  replacementAlert.value = ''
  void runReplacement(
    (rpc, _current, key) => openReplacement(rpc, payload, key),
    () => {
      replacementNotice.value = 'Vertretungsanfrage veröffentlicht.'
      replacementCandidates.value = []
      candidatesSearched.value = false
      replacementRetry.value++
    },
  )
}

function acceptReplacement(offer: ReplacementOffer) {
  replacementNotice.value = ''
  replacementAlert.value = ''
  void runReplacement(
    (rpc, _current, key) => claimReplacement(rpc, offer, key),
    (result) => {
      const text = replacementClaimMessage(result.status)
      if (result.status === 'confirmed' || result.status === 'already_assigned') {
        replacementNotice.value = text
        reload()
      } else {
        replacementAlert.value = text
      }
      replacementRetry.value++
    },
  )
}

function withdrawReplacement(offer: ReplacementOffer) {
  replacementNotice.value = ''
  replacementAlert.value = ''
  void runReplacement(
    (rpc, _current, key) => cancelReplacement(rpc, offer, key),
    () => {
      replacementNotice.value = 'Vertretungsangebot zurückgezogen.'
      replacementRetry.value++
    },
  )
}

const {
  permissions,
  capabilities,
  selected,
  inspectorOpen,
  search,
  history,
  filters,
  invalidRange,
  items,
  cursor,
  loading,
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
} = useJobsBoard()
</script>

<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-5" aria-label="Auftragsübersicht">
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
        :items="items"
        :selected="selected"
        :loading="loading"
        :failure="failure"
        :cursor="cursor"
        @select="select"
        @retry="load()"
        @load-more="load(true)"
      />
    </section>
    <DetailInspector
      :open="inspectorOpen"
      :title="detail?.title || 'Auftragsdetails'"
      @update:open="!$event && select()"
    >
      <template v-if="detail" #metadata>
        <Badge>{{ jobStatus[detail.status] }}</Badge>
        <Badge v-if="detail.company_internal" variant="secondary">Intern</Badge>
      </template>
      <template v-if="detail">
        <JobOverview
          :job="detail"
          :allocation="review?.state === 'accepted' ? review.allocation : undefined"
          :verified="!!review || !!detail.dispatch_only"
        />
        <JobAcceptance
          v-if="review"
          v-model="agreed"
          :version="detail.terms_version"
          :review="review"
          :notice="notice"
          :busy="busy"
          @accept="accept"
          @retry="refresh++"
        />
        <AsyncState v-else-if="!detail.dispatch_only" :state="reviewError ?? 'loading'" @retry="refresh++" />
        <JobStaffing :job="detail" @changed="staffingChanged" />
        <template v-if="!detail.dispatch_only">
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
            @saved="reload"
          />
          <JobLinks :job="detail.id" :lms="capabilities?.lms === true" />
          <JobRequirements
            v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
            :job="detail.id"
          />
          <JobBriefing :job="detail" />
          <JobPublication
            v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
            :job="detail.id"
            @changed="reload"
          />
          <template v-if="review?.state === 'accepted'">
            <Button variant="outline" as-child
              ><RouterLink :to="{ path: '/changes', query: { claim: review.allocation.id } }"
                >Änderungen anfragen</RouterLink
              ></Button
            >
            <JobSickDay :assignment="review.allocation" :zone="detail.time_zone" @released="released" />
          </template>
        </template>
      </template>
      <AsyncState
        v-else
        :state="detailError ?? 'loading'"
        :message="selected ? undefined : 'Der Auftragslink ist ungültig.'"
        @retry="refresh++"
      />
    </DetailInspector>
  </div>
</template>
