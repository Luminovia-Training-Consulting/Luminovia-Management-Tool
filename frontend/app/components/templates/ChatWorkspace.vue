<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import ChatDirectoryPane from '~/components/organisms/ChatDirectoryPane.vue'
import ChatWorkspaceThreadSearch from '~/components/organisms/ChatWorkspaceThreadSearch.vue'
import ChatThreadPane from '~/components/templates/ChatThreadPane.vue'
import { useChatWorkspace } from '~/composables/chat/useChatWorkspace'
import { portalCardClass } from '~/lib/tones'

const ChatContactsPanel = defineAsyncComponent(() => import('~/components/templates/ChatContactsPanel.vue'))
const ChatTools = defineAsyncComponent(() => import('~/components/templates/ChatTools.vue'))
const ChatWorkspaceArchiveModal = defineAsyncComponent(
  () => import('~/components/organisms/ChatWorkspaceArchiveModal.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const {
  actor,
  scope,
  selectedId,
  anchor,
  rooms,
  selected,
  pinnedOrder,
  search,
  archive,
  unread,
  roomKind,
  limit,
  showFilters,
  category,
  filterKey,
  facetsLoaded,
  facetStatus,
  retryFilters,
  categories,
  choices,
  filtered,
  visible,
  hasActiveFilters,
  toggleFilters,
  resetFilters,
  directoryLoading,
  directoryError,
  pinsAvailable,
  refreshVersion,
  threadBusy,
  threadSearchOpen,
  lounge,
  removing,
  notice,
  directoryToolOpen,
  contactsOpen,
  archiveDialogOpen,
  archiveItems,
  archiveLoading,
  archiveError,
  archiveBusy,
  archiveFeedback,
  confirmDeleteArchiveId,
  canDeleteRooms,
  deleteRoomTarget,
  deleteCtx,
  contactTarget,
  threadSearch,
  searchResults,
  searchHasMore,
  searchLoadingMore,
  searchLoading,
  searchError,
  searchedTerm,
  searchRetry,
  loadChatArchives,
  openArchiveDialog,
  onArchiveDialogToggle,
  exportChatArchive,
  deleteChatArchive,
  onRoomDeleted,
  changed,
  select,
  closeThreadSearch,
  selectSearchHit,
  contactStarted,
  removeRoom,
  revokeRoom,
  enterLounge,
  removeMany,
  archiveMany,
  markReadMany,
  markUnreadMany,
  pinMany,
  muteMany,
  refresh,
  loadOlderSearchHits,
  exportSearchCsv,
  exportSearchJson,
  exportTranscript,
} = useChatWorkspace()
</script>

<template>
  <UCard
    :class="[
      portalCardClass({ accent: 'blue' }),
      'flex min-h-0 min-w-0 flex-1 overflow-hidden max-lg:h-[calc(100dvh-10rem-env(safe-area-inset-bottom))] max-lg:max-h-[calc(100svh-10rem-env(safe-area-inset-bottom))] sm:max-lg:h-[calc(100dvh-10.5rem-env(safe-area-inset-bottom))] sm:max-lg:max-h-[calc(100svh-10.5rem-env(safe-area-inset-bottom))] lg:h-[calc(100dvh-10rem)] lg:min-h-[26rem]',
    ]"
    :ui="{ body: 'flex h-full min-h-0 min-w-0 flex-1 overflow-hidden p-0 sm:p-0' }"
  >
    <ChatDirectoryPane
      v-model:search="search"
      v-model:unread="unread"
      v-model:archive="archive"
      v-model:room-kind="roomKind"
      v-model:category="category"
      v-model:filter-key="filterKey"
      :contacts-open="contactsOpen"
      :rooms="rooms"
      :filtered-count="filtered.length"
      :visible="visible"
      :selected-id="selectedId"
      :has-selected="!!selected"
      :directory-loading="directoryLoading"
      :directory-error="directoryError"
      :action-busy="threadBusy || removing"
      :pins-available="pinsAvailable"
      :categories="categories"
      :choices="choices"
      :facets-loaded="facetsLoaded"
      :facet-status="facetStatus"
      :show-filters="showFilters"
      :has-active-filters="hasActiveFilters"
      :lounge-available="lounge"
      :lounge-active="selected?.kind === 'general'"
      @open-directory="directoryToolOpen = true"
      @open-contacts="contactsOpen = true"
      @open-lounge="enterLounge"
      @remove="removeMany"
      @archive-many="archiveMany"
      @mark-read-many="markReadMany"
      @mark-unread-many="markUnreadMany"
      @pin-many="pinMany"
      @mute-many="muteMany"
      @refresh="refresh"
      @toggle-filters="toggleFilters"
      @retry-filters="retryFilters++"
      @reset-filters="resetFilters"
      @select="select"
      @load-more="limit += 50"
    >
      <template #contacts>
        <ChatContactsPanel
          v-if="actor"
          :actor="actor"
          :scope="scope"
          :target="contactTarget"
          @started="contactStarted"
          @close="contactTarget === undefined ? (contactsOpen = false) : select(selectedId, anchor)"
        />
      </template>
    </ChatDirectoryPane>
    <div
      v-if="selected && actor"
      class="flex min-h-0 min-w-0 flex-1 flex-col"
      :class="contactsOpen ? 'hidden md:flex' : ''"
    >
      <ChatThreadPane
        :actor="actor"
        :scope="scope"
        :room="selected"
        :anchor="anchor"
        :pins-available="pinsAvailable"
        :order="pinnedOrder"
        :refresh-version="refreshVersion"
        :hidden-on-mobile="contactsOpen"
        :search-open="threadSearchOpen || Boolean(threadSearch.trim())"
        @context="select(selected.id, $event)"
        @close="select()"
        @refresh="refresh"
        @busy="threadBusy = $event"
        @denied="removeRoom"
        @revoke="revokeRoom"
        @changed="changed"
        @toggle-search="threadSearchOpen = !threadSearchOpen"
        @open-archive="openArchiveDialog"
      >
        <template #search>
          <ChatWorkspaceThreadSearch
            v-model:search="threadSearch"
            :open="threadSearchOpen"
            :loading="searchLoading"
            :error="searchError"
            :results="searchResults"
            :searched-term="searchedTerm"
            :has-more="searchHasMore"
            :loading-more="searchLoadingMore"
            @close="closeThreadSearch"
            @retry="searchRetry++"
            @export-csv="exportSearchCsv"
            @export-json="exportSearchJson"
            @select-hit="selectSearchHit"
            @load-more="loadOlderSearchHits"
          />
        </template>
      </ChatThreadPane>
    </div>
    <div v-else class="hidden flex-1 items-center justify-center p-6 md:flex">
      <UEmpty
        icon="i-lucide-message-square"
        title="Kein Gespräch ausgewählt"
        description="Wähle ein Gespräch aus."
        variant="naked"
        class="border-0 bg-transparent"
      />
    </div>
  </UCard>
  <p v-if="notice" role="alert" class="mt-2 text-sm text-error">{{ notice }}</p>
  <ChatWorkspaceArchiveModal
    v-if="archiveDialogOpen && selected && actor"
    :open="archiveDialogOpen"
    :room-title="selected.title"
    :items="archiveItems"
    :loading="archiveLoading"
    :error="archiveError"
    :busy="archiveBusy"
    :feedback="archiveFeedback"
    :confirm-delete-id="confirmDeleteArchiveId"
    @update:open="onArchiveDialogToggle"
    @export-transcript="exportTranscript"
    @export-archive="exportChatArchive"
    @refresh="loadChatArchives"
    @request-delete="confirmDeleteArchiveId = $event"
    @cancel-delete="confirmDeleteArchiveId = ''"
    @confirm-delete="deleteChatArchive"
  />
  <ChatTools
    v-if="directoryToolOpen && actor"
    :actor="actor"
    mode="directory"
    :room="selected"
    :order="pinnedOrder"
    :mentions="[]"
    :connected="false"
    @close="directoryToolOpen = false"
    @done="changed"
  />
  <PermanentDeletionDialog
    v-if="canDeleteRooms && deleteRoomTarget && deleteCtx"
    :open="true"
    :ctx="deleteCtx"
    kind="chat_room"
    :target-id="deleteRoomTarget.id"
    :target-label="deleteRoomTarget.title"
    @update:open="(value: boolean) => !value && (deleteRoomTarget = undefined)"
    @deleted="onRoomDeleted"
  />
</template>
