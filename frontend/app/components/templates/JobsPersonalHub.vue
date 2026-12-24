<script setup lang="ts">
import JobsPersonalHubFavouritePickers from '~/components/organisms/JobsPersonalHubFavouritePickers.vue'
import JobsPersonalHubFavouritesTab from '~/components/organisms/JobsPersonalHubFavouritesTab.vue'
import JobsPersonalHubRecommendationsTab from '~/components/organisms/JobsPersonalHubRecommendationsTab.vue'
import JobsPersonalHubWaitlistTab from '~/components/organisms/JobsPersonalHubWaitlistTab.vue'
import { useJobsPersonalHub } from '~/composables/jobs/useJobsPersonalHub'

const emit = defineEmits<{ select: [id: string] }>()

const {
  tabItems,
  activeTab,
  favouritesLimit,
  recommendations,
  recsLoaded,
  recsLoading,
  recsError,
  recSearch,
  recFilter,
  recSort,
  filteredRecommendations,
  recActiveFilters,
  resetRecFilters,
  favourites,
  favsLoaded,
  favsLoading,
  favsSearching,
  favsError,
  orgSearch,
  favSearch,
  favKindFilter,
  favSort,
  selectedFavKeys,
  favBusyKey,
  favBulkBusy,
  topicsLoading,
  topicsError,
  topicSearch,
  starredOrgIds,
  starredTopicIds,
  favouritesFull,
  filteredFavourites,
  favActiveFilters,
  resetFavFilters,
  filteredTopics,
  selectedFavItems,
  setFavSelection,
  selectAllVisibleFavs,
  clearFavSelection,
  waitlist,
  waitlistLoaded,
  waitlistLoading,
  waitlistError,
  waitlistSearch,
  waitlistFilter,
  waitlistSort,
  selectedWaitlistIds,
  waitlistBusyId,
  waitlistBulkBusy,
  filteredWaitlist,
  waitlistActiveFilters,
  resetWaitlistFilters,
  selectedWaitlistEntries,
  setWaitlistSelection,
  selectAllVisibleWaitlist,
  clearWaitlistSelection,
  actionNotice,
  actionError,
  formatStart,
  exportRecommendationsCsv,
  exportFavouritesCsv,
  exportWaitlistCsv,
  loadRecommendations,
  loadFavourites,
  loadWaitlist,
  setFavouriteState,
  bulkRemoveFavourites,
  removeFromWaitlist,
  bulkLeaveWaitlist,
} = useJobsPersonalHub()
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <UAlert v-if="actionNotice" color="success" variant="subtle" role="status" :description="actionNotice" />
    <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :description="actionError" />

    <UTabs
      :model-value="activeTab"
      :items="tabItems"
      aria-label="Empfehlungen, Favoriten und Warteliste"
      class="w-full min-w-0"
      :ui="{ list: 'w-full justify-start overflow-x-auto', content: 'min-w-0 pt-2' }"
      @update:model-value="activeTab = String($event)"
    >
      <template #recommendations>
        <JobsPersonalHubRecommendationsTab
          v-model:search="recSearch"
          v-model:filter="recFilter"
          v-model:sort="recSort"
          :recommendations="recommendations"
          :filtered-recommendations="filteredRecommendations"
          :loaded="recsLoaded"
          :loading="recsLoading"
          :error="recsError"
          :has-active-filters="recActiveFilters.length > 0"
          :format-start="formatStart"
          @select="emit('select', $event)"
          @export-csv="exportRecommendationsCsv"
          @refresh="loadRecommendations(true)"
          @reset-filters="resetRecFilters"
        />
      </template>

      <template #favourites>
        <JobsPersonalHubFavouritesTab
          v-model:search="favSearch"
          v-model:kind-filter="favKindFilter"
          v-model:sort="favSort"
          :items="favourites.items"
          :filtered-items="filteredFavourites"
          :selected-items="selectedFavItems"
          :selected-keys="selectedFavKeys"
          :loaded="favsLoaded"
          :loading="favsLoading"
          :searching="favsSearching"
          :error="favsError"
          :favourites-full="favouritesFull"
          :favourites-limit="favouritesLimit"
          :busy-key="favBusyKey"
          :bulk-busy="favBulkBusy"
          :has-active-filters="favActiveFilters.length > 0"
          @retry="loadFavourites(orgSearch, true)"
          @refresh="loadFavourites(orgSearch, true, true)"
          @export-csv="exportFavouritesCsv"
          @reset-filters="resetFavFilters"
          @set-selection="setFavSelection"
          @select-all="selectAllVisibleFavs"
          @clear-selection="clearFavSelection"
          @bulk-remove="bulkRemoveFavourites"
          @remove-favourite="(kind, id, label) => setFavouriteState(kind, id, false, label)"
        >
          <template #pickers>
            <JobsPersonalHubFavouritePickers
              v-model:topic-search="topicSearch"
              v-model:org-search="orgSearch"
              :filtered-topics="filteredTopics"
              :topics-loading="topicsLoading"
              :topics-error="topicsError"
              :starred-topic-ids="starredTopicIds"
              :organisations="favourites.organisations"
              :orgs-searching="favsSearching"
              :starred-org-ids="starredOrgIds"
              :favourites-full="favouritesFull"
              :busy-key="favBusyKey"
              :bulk-busy="favBulkBusy"
              @set-favourite="setFavouriteState"
            />
          </template>
        </JobsPersonalHubFavouritesTab>
      </template>

      <template #waitlist>
        <JobsPersonalHubWaitlistTab
          v-model:search="waitlistSearch"
          v-model:filter="waitlistFilter"
          v-model:sort="waitlistSort"
          :entries="waitlist"
          :filtered-entries="filteredWaitlist"
          :selected-entries="selectedWaitlistEntries"
          :selected-ids="selectedWaitlistIds"
          :loaded="waitlistLoaded"
          :loading="waitlistLoading"
          :error="waitlistError"
          :busy-id="waitlistBusyId"
          :bulk-busy="waitlistBulkBusy"
          :has-active-filters="waitlistActiveFilters.length > 0"
          :format-start="formatStart"
          @select="emit('select', $event)"
          @export-csv="exportWaitlistCsv"
          @refresh="loadWaitlist(true)"
          @reset-filters="resetWaitlistFilters"
          @set-selection="setWaitlistSelection"
          @select-all="selectAllVisibleWaitlist"
          @clear-selection="clearWaitlistSelection"
          @bulk-leave="bulkLeaveWaitlist"
          @leave="removeFromWaitlist"
        />
      </template>
    </UTabs>
  </div>
</template>
