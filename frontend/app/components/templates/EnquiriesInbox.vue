<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CasePagination from '~/components/molecules/CasePagination.vue'
import EnquiriesInboxFilters, { type EnquirySortBy } from '~/components/molecules/EnquiriesInboxFilters.vue'
import EnquiriesInboxBulkModal from '~/components/organisms/EnquiriesInboxBulkModal.vue'
import EnquiriesInboxList from '~/components/organisms/EnquiriesInboxList.vue'
import { useEnquiriesInboxBulk } from '~/composables/enquiries/useEnquiriesInboxBulk'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { fetchEnquiries, type Cursor } from '~/lib/enquiry-desk'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'

const EnquiryDetail = defineAsyncComponent(() => import('~/components/templates/EnquiryDetail.vue'))

const route = useRoute()
const router = useRouter()
const mobileNavItems: DropdownMenuItem[][] = [
  [
    { label: 'Kurse', icon: 'i-lucide-book-open', onSelect: () => void router.push('/courses') },
    {
      label: 'Unternehmen / Self-Service',
      icon: 'i-lucide-building-2',
      onSelect: () => void router.push('/companies'),
    },
    {
      label: 'Kursimport & Export',
      icon: 'i-lucide-file-json',
      onSelect: () => void router.push('/courses/exchange'),
    },
  ],
]
const id = computed(() => String(('id' in route.params ? route.params.id : '') || ''))
const { permissions, session } = usePortalAuth()
const actorId = computed(() => session.value?.user.id ?? '')
const permitted = computed(() => permissions.value.includes('organisations.manage'))
const invalidId = computed(() => Boolean(id.value && !z.uuid().safeParse(id.value).success))
const { request, online, refresh } = useScopedRpc(() => permitted.value && !id.value)
const term = ref('')
const sortBy = ref<EnquirySortBy>('newest')
const unassignedOnly = ref(false)
const filter = shallowRef({ term: '', status: '', pages: [null] as Cursor[] })
const page = computed(() => filter.value.pages.length)
let searchTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => {
  if (searchTimer) clearTimeout(searchTimer)
})

const {
  value: inbox,
  state,
  reload,
} = useScopedRead(
  request,
  () => (id.value ? '' : JSON.stringify(filter.value)),
  (rpc) =>
    fetchEnquiries(rpc, {
      term: filter.value.term,
      status: filter.value.status,
      cursor: filter.value.pages.at(-1) ?? null,
    }),
  0,
  { cacheKey: 'enquiries:inbox' },
)

const unassignedCount = computed(
  () => (inbox.value?.items ?? []).filter((row) => !row.responsible_name).length,
)
const visibleItems = computed(() => {
  const rows = (inbox.value?.items ?? []).filter((row) => !unassignedOnly.value || !row.responsible_name)
  const sorted = [...rows]
  if (sortBy.value === 'oldest') {
    sorted.sort((a, b) => Date.parse(a.received_at) - Date.parse(b.received_at))
  } else if (sortBy.value === 'updated') {
    sorted.sort((a, b) => Date.parse(b.updated_at) - Date.parse(a.updated_at))
  } else if (sortBy.value === 'company') {
    sorted.sort((a, b) => a.company_name.localeCompare(b.company_name, 'de'))
  } else {
    sorted.sort((a, b) => Date.parse(b.received_at) - Date.parse(a.received_at))
  }
  return sorted
})

const {
  selectedIds,
  bulkMode,
  bulkAssignee,
  bulkStatus,
  bulkReason,
  bulkNote,
  bulkBusy,
  bulkNotice,
  bulkError,
  assigningId,
  commonNextStatuses,
  bulkAssigneeItems,
  bulkStatusItems,
  resetBulk,
  pruneSelection,
  quickAssignSelf,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  exportEnquiriesCsv,
  exportEnquiriesJson,
  openBulkAssign,
  openBulkStatus,
  openBulkNote,
  submitBulkTriage,
} = useEnquiriesInboxBulk({ request, actorId, visibleItems, reload })

watch(
  request,
  () => {
    if (searchTimer) clearTimeout(searchTimer)
    term.value = ''
    sortBy.value = 'newest'
    unassignedOnly.value = false
    filter.value = { term: '', status: '', pages: [null] }
    resetBulk()
  },
  { flush: 'sync' },
)

watch(term, (next) => {
  if (searchTimer) clearTimeout(searchTimer)
  const trimmed = next.trim()
  if (trimmed === filter.value.term) return
  if (!trimmed) {
    filter.value = { term: '', status: filter.value.status, pages: [null] }
    return
  }
  searchTimer = setTimeout(() => {
    if (filter.value.term !== trimmed) {
      filter.value = { term: trimmed, status: filter.value.status, pages: [null] }
    }
  }, 250)
})

watch(inbox, () => {
  clearSelection()
})

watch(visibleItems, (items) => {
  pruneSelection(items)
})

function search(nextStatus = filter.value.status) {
  if (searchTimer) clearTimeout(searchTimer)
  const next = { term: term.value.trim(), status: nextStatus, pages: [null] }
  if (JSON.stringify(next) === JSON.stringify(filter.value)) reload()
  else filter.value = next
}

function selectStatusChip(value: string) {
  search(value)
}

function turn(next: boolean) {
  const pages = filter.value.pages
  if ((next && !inbox.value?.next) || (!next && pages.length === 1)) return
  filter.value = { ...filter.value, pages: next ? [...pages, inbox.value!.next] : pages.slice(0, -1) }
}

const sortItems: PortalSelectItem[] = [
  selectItem('Neueste zuerst', 'newest'),
  selectItem('Älteste zuerst', 'oldest'),
  selectItem('Zuletzt aktualisiert', 'updated'),
  selectItem('Unternehmen (A–Z)', 'company'),
]

function setSortBy(value: unknown) {
  if (value === 'newest' || value === 'oldest' || value === 'updated' || value === 'company') {
    sortBy.value = value
  }
}
</script>

<template>
  <AsyncState v-if="!permitted || invalidId" state="denied" />
  <EnquiryDetail v-else-if="id" :id="id" />
  <div v-else class="grid gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      eyebrow="Kundenanfragen"
      title="Anfragen-Posteingang"
      description="Neue Schulungsanfragen sichten, zuweisen und in Kursentwürfe überführen. Unternehmen können Kurse und JSON-Daten auch selbst über Kurse bzw. Kursimport hochladen."
    >
      <template #actions>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="!visibleItems.length"
          @click="exportEnquiriesCsv"
        >
          {{ selectedIds.length ? `Auswahl als CSV (${selectedIds.length})` : 'CSV exportieren' }}
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="!visibleItems.length"
          @click="exportEnquiriesJson"
        >
          {{ selectedIds.length ? `Auswahl als JSON (${selectedIds.length})` : 'JSON exportieren' }}
        </UButton>
        <UDropdownMenu :items="mobileNavItems" :content="{ align: 'end' }">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-ellipsis"
            class="rounded-full sm:hidden"
            aria-label="Weitere Bereiche"
          >
            Mehr
          </UButton>
        </UDropdownMenu>
        <UButton
          to="/courses"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-book-open"
          class="hidden rounded-full sm:inline-flex"
        >
          Kurse
        </UButton>
        <UButton
          to="/companies"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-building-2"
          class="hidden rounded-full sm:inline-flex"
        >
          Unternehmen / Self-Service
        </UButton>
        <UButton
          to="/courses/exchange"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-file-json"
          class="hidden rounded-full sm:inline-flex"
        >
          Kursimport &amp; Export
        </UButton>
      </template>
    </PageHeader>
    <EnquiriesInboxFilters
      v-model:term="term"
      v-model:unassigned-only="unassignedOnly"
      :sort-by="sortBy"
      :sort-items="sortItems"
      :selected-status="filter.status"
      :has-request="Boolean(request)"
      :has-inbox="Boolean(inbox)"
      :unassigned-count="unassignedCount"
      @submit="search()"
      @select-status="selectStatusChip"
      @update:sort-by="setSortBy"
    />
    <UAlert v-if="bulkNotice" color="success" variant="soft" role="status" :description="bulkNotice" />
    <UAlert v-if="bulkError" color="error" variant="soft" role="alert" :description="bulkError" />
    <AsyncState
      v-if="!online"
      state="unavailable"
      message="Anfragen sind nur online verfügbar."
      @retry="refresh"
    />
    <AsyncState v-else-if="!inbox" :state="state" @retry="reload" />
    <template v-else>
      <EnquiriesInboxList
        :visible-items="visibleItems"
        :selected-ids="selectedIds"
        :bulk-busy="bulkBusy"
        :actor-id="actorId"
        :assigning-id="assigningId"
        :unassigned-only="unassignedOnly"
        @select-all="selectAllVisible"
        @clear-selection="clearSelection"
        @open-bulk-assign="openBulkAssign"
        @open-bulk-status="openBulkStatus"
        @open-bulk-note="openBulkNote"
        @toggle-select="toggleSelect"
        @quick-assign-self="quickAssignSelf"
      />
      <CasePagination :page="page" :more="!!inbox.next" @previous="turn(false)" @next="turn(true)" />
    </template>
    <EnquiriesInboxBulkModal
      :bulk-mode="bulkMode"
      :selected-count="selectedIds.length"
      :bulk-busy="bulkBusy"
      :bulk-error="bulkError"
      :bulk-assignee="bulkAssignee"
      :bulk-status="bulkStatus"
      :bulk-reason="bulkReason"
      :bulk-note="bulkNote"
      :bulk-assignee-items="bulkAssigneeItems"
      :bulk-status-items="bulkStatusItems"
      :common-next-statuses="commonNextStatuses"
      @close="bulkMode = null"
      @submit="submitBulkTriage"
      @update:bulk-assignee="bulkAssignee = $event"
      @update:bulk-status="bulkStatus = $event"
      @update:bulk-reason="bulkReason = $event"
      @update:bulk-note="bulkNote = $event"
    />
  </div>
</template>
