<script setup lang="ts">
import { useToast } from '#imports'
import { computed, onMounted, onUnmounted, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import NotificationGroupList from '~/components/organisms/NotificationGroupList.vue'
import NotificationToolbar from '~/components/organisms/NotificationToolbar.vue'
import { useNotificationsFilters } from '~/composables/notifications/useNotificationsFilters'
import { useNotificationsInbox } from '~/composables/notifications/useNotificationsInbox'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSelection } from '~/composables/useSelection'
import { useUnreadNotifications } from '~/composables/useUnreadNotifications'
import { portalCardClass } from '~/lib/tones'

const toast = useToast()
const selection = useSelection()
const { capabilities } = useInstallation()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const unreadStore = useUnreadNotifications()
const selectedIds = computed(() => selection.selectedSet.value)

function clearSelection() {
  selection.clear()
}

const {
  inbox,
  zone,
  unreadOnly,
  loading,
  busy,
  failure,
  confirm,
  actionError,
  abortRequest,
  abortAllActions,
  markIds,
  markOnOpen,
  act,
  toggleUnread,
  offline,
  load,
  applyUnreadMutation,
} = useNotificationsInbox({
  getClient: () => client,
  getSession: () => session.value,
  getIsInternal: () => capabilities.value?.edition === 'internal',
  unreadStore,
  clearSelection,
  toast,
})

const {
  activeCategory,
  query,
  categories,
  visibleItems,
  unreadVisibleCount,
  unreadCategoryIds,
  groups,
  allLoadedSelected,
  emptyMessage,
  exportCsv,
  exportJson,
} = useNotificationsFilters({
  getInbox: () => inbox.value,
  getUnreadOnly: () => unreadOnly.value,
  getZone: () => zone.value,
  getSelectedIds: () => selectedIds.value,
})

watch([activeCategory, query], () => {
  if (!selection.count.value) return
  const valid = new Set(visibleItems.value.map((item) => item.id))
  const next = selection.selected.value.filter((id) => valid.has(id))
  if (next.length !== selection.count.value) selection.setAll(next)
})

function toggleSelect(id: string, shiftKey = false) {
  selection.toggle(id, {
    shiftKey,
    orderedIds: visibleItems.value.map((item) => item.id),
  })
}

function selectAllLoaded() {
  selection.setAll(visibleItems.value.map((item) => item.id))
}

function selectUnreadLoaded() {
  selection.setAll(visibleItems.value.filter((item) => item.read_at === null).map((item) => item.id))
}

async function bulkMark(read: boolean) {
  const visibleIds = new Set(visibleItems.value.map((item) => item.id))
  const ids = [...selectedIds.value].filter((id) => visibleIds.has(id))
  await markIds(ids, read)
}

async function markCategoryRead() {
  if (!unreadCategoryIds.value.length) return
  await markIds(unreadCategoryIds.value, true)
}

watch(unreadStore.lastMutation, applyUnreadMutation)

watch(
  [() => session.value?.user.id ?? '', () => permissions.value.join(',')],
  () => {
    abortAllActions()
    query.value = ''
    activeCategory.value = 'all'
    unreadOnly.value = false
    clearSelection()
    void load()
  },
  { immediate: true, flush: 'sync' },
)
onMounted(() => window.addEventListener('offline', offline))
onUnmounted(() => {
  abortRequest()
  abortAllActions()
  window.removeEventListener('offline', offline)
})
</script>
<template>
  <div class="space-y-4">
    <nav aria-label="Mitteilungen" class="flex flex-wrap items-center justify-end gap-2">
      <UButton
        v-if="!capabilities?.academy"
        to="/announcements"
        color="neutral"
        variant="outline"
        icon="i-lucide-megaphone"
        class="rounded-full"
      >
        Ankündigungen
      </UButton>
      <UButton
        to="/settings"
        color="neutral"
        variant="outline"
        icon="i-lucide-settings-2"
        class="rounded-full"
      >
        Einstellungen
      </UButton>
    </nav>
    <UCard
      :class="[portalCardClass({ accent: 'peach' }), 'overflow-hidden rounded-2xl']"
      :ui="{ body: 'p-0 sm:p-0' }"
    >
      <NotificationToolbar
        v-model:query="query"
        v-model:confirm="confirm"
        :inbox="inbox"
        :zone="zone"
        :unread-only="unreadOnly"
        :busy="busy"
        :loaded-count="visibleItems.length"
        :unread-loaded-count="unreadVisibleCount"
        :selected-count="selectedIds.size"
        :all-loaded-selected="allLoadedSelected"
        @refresh="load()"
        @toggle-unread="toggleUnread"
        @select-all="selectAllLoaded"
        @select-unread="selectUnreadLoaded"
        @clear-selection="clearSelection"
        @bulk-mark="bulkMark"
        @export-csv="exportCsv"
        @export-json="exportJson"
        @action="act"
      />
      <div class="space-y-5 p-3.5 sm:p-5">
        <div
          v-if="categories.length"
          role="group"
          aria-label="Kategorien filtern"
          class="flex flex-wrap items-center gap-2"
        >
          <UButton
            v-for="chip in categories"
            :key="chip.id"
            type="button"
            size="sm"
            class="rounded-full"
            :color="activeCategory === chip.id ? 'primary' : 'neutral'"
            :variant="activeCategory === chip.id ? 'soft' : 'outline'"
            :aria-pressed="activeCategory === chip.id"
            @click="activeCategory = chip.id"
          >
            {{ chip.label }}
            <span class="text-xs opacity-75 tabular-nums">{{ chip.count }}</span>
          </UButton>
          <UButton
            v-if="activeCategory !== 'all' && unreadCategoryIds.length"
            type="button"
            size="sm"
            class="rounded-full"
            color="neutral"
            variant="soft"
            :disabled="busy"
            @click="markCategoryRead"
          >
            Kategorie als gelesen markieren ({{ unreadCategoryIds.length }})
          </UButton>
        </div>
        <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :description="actionError" />
        <AsyncState v-if="failure" :state="failure" @retry="load()" />
        <NotificationGroupList
          v-else-if="inbox"
          :groups="groups"
          :empty-message="emptyMessage"
          :internal="capabilities?.edition === 'internal'"
          :busy="busy"
          :has-more="inbox.more"
          :selected-ids="selectedIds"
          @toggle-select="toggleSelect"
          @action="act"
          @open="markOnOpen"
          @load-more="load(true)"
        />
        <AsyncState v-if="loading" state="loading" variant="rows" :count="inbox ? 2 : 4" />
      </div>
    </UCard>
  </div>
</template>
