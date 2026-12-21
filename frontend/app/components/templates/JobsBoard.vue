<script setup lang="ts">
import { RouterLink } from 'vue-router'
import AsyncState from '~/components/molecules/AsyncState.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import JobAcceptance from '~/components/organisms/JobAcceptance.vue'
import JobBoardCard from '~/components/organisms/JobBoardCard.vue'
import JobOverview from '~/components/organisms/JobOverview.vue'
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
import { jobStatus } from '~/lib/jobs'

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
