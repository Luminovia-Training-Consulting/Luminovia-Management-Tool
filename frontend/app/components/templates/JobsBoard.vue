<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { ArrowLeft } from 'lucide-vue-next'
import { defineAsyncComponent, nextTick, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import AsyncState from '~/components/molecules/AsyncState.vue'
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
import { jobCustomer, jobMode, jobStatus } from '~/lib/jobs'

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

let listScroll = 0
watch(inspectorOpen, (open, wasOpen) => {
  if (typeof window === 'undefined' || open === wasOpen) return
  if (open) listScroll = window.scrollY
  const top = open ? 0 : listScroll
  void nextTick(() => window.scrollTo({ top }))
})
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
    <article
      v-if="inspectorOpen"
      class="mx-auto grid w-full max-w-6xl min-w-0 gap-5"
      :aria-label="detail?.title || 'Auftragsdetails'"
    >
      <div>
        <Button variant="ghost" class="-ml-2 rounded-full text-muted-foreground" @click="select()">
          <ArrowLeft aria-hidden="true" />
          Zurück zur Übersicht
        </Button>
      </div>
      <template v-if="detail">
        <header
          class="grid gap-4 rounded-3xl border border-hairline/90 bg-linear-to-br from-primary/15 via-card to-card p-6 shadow-xs sm:p-8"
        >
          <div class="flex flex-wrap items-center gap-2">
            <Badge
              :variant="detail.status === 'published' ? 'success' : 'secondary'"
              class="rounded-full px-3"
              >{{ jobStatus[detail.status] }}</Badge
            >
            <Badge v-if="detail.company_internal" variant="secondary" class="rounded-full px-3">Intern</Badge>
            <Badge variant="outline" class="rounded-full px-3">{{ jobMode(detail) }}</Badge>
          </div>
          <h2 class="font-display text-2xl leading-tight font-bold tracking-tight wrap-anywhere sm:text-3xl">
            {{ detail.title }}
          </h2>
          <p v-if="jobCustomer(detail)" class="text-sm text-muted-foreground wrap-anywhere">
            Unternehmen: {{ jobCustomer(detail) }}
          </p>
        </header>
        <div class="grid min-w-0 items-start gap-5 lg:grid-cols-[minmax(0,1fr)_minmax(18rem,22rem)]">
          <JobOverview
            class="lg:col-start-1"
            :job="detail"
            :allocation="review?.state === 'accepted' ? review.allocation : undefined"
            :verified="!!review || !!detail.dispatch_only"
          />
          <aside
            class="grid min-w-0 gap-5 lg:sticky lg:top-24 lg:col-start-2 lg:row-span-2 lg:row-start-1"
            aria-label="Annahme"
          >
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
            <AsyncState
              v-else-if="!detail.dispatch_only"
              :state="reviewError ?? 'loading'"
              @retry="refresh++"
            />
          </aside>
          <Card
            class="grid min-w-0 gap-3 rounded-2xl border-t-4 border-t-calendar-slate lg:col-start-1"
            aria-label="Weitere Bereiche"
          >
            <h3 class="font-display text-lg font-bold tracking-tight">Weitere Bereiche</h3>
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
                <Button variant="outline" class="justify-self-start rounded-full" as-child
                  ><RouterLink :to="{ path: '/changes', query: { claim: review.allocation.id } }"
                    >Änderungen anfragen</RouterLink
                  ></Button
                >
                <JobSickDay :assignment="review.allocation" :zone="detail.time_zone" @released="released" />
              </template>
            </template>
          </Card>
        </div>
      </template>
      <AsyncState
        v-else
        :state="detailError ?? 'loading'"
        :message="selected ? undefined : 'Der Auftragslink ist ungültig.'"
        @retry="refresh++"
      />
    </article>
  </div>
</template>
