<script setup lang="ts">
import { ref, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import OrderHistorySection from '~/components/molecules/OrderHistorySection.vue'
import OrderListHeader from '~/components/molecules/OrderListHeader.vue'
import type { JobError } from '~/lib/jobs'
import type { AssignmentEvent, Order } from '~/lib/orders'
import { portalCardClass } from '~/lib/tones'

type OrderSortBy = 'default' | 'title-asc' | 'title-desc' | 'lecturer'
interface OrderFilterPill {
  key: string
  label: string
  clear: () => void
}

defineProps<{
  orderView: 'mine' | 'all'
  receipt: string
  month: Date | null
  monthLabel: string
  showLimitNotice: boolean
  hasBoardLecturers: boolean
  lecturerFilter: string
  lecturerFilterItems: Array<{ label: string; value: string }>
  sortBy: OrderSortBy
  sortByItems: Array<{ label: string; value: OrderSortBy }>
  refreshing: boolean
  sortedOrders: ReadonlyArray<Order>
  selectedOrderIds: ReadonlyArray<string>
  csvBusy: boolean
  icsBusy: boolean
  activeOrderFilters: ReadonlyArray<OrderFilterPill>
  csvNotice: string
  listError: string
  status?: JobError | 'loading'
  selectedId?: string
  canManageJobs: boolean
  hasJobDeleteAccess: boolean
  allHasMore: boolean
  loadingMore: boolean
  loadMoreError: string
  historyOpen: boolean
  historyStatus?: JobError | 'loading'
  historyRows: AssignmentEvent[]
  historyPage: number
  historyMore: boolean
}>()

const query = defineModel<string>('query', { required: true })
const selectMode = defineModel<boolean>('selectMode', { required: true })

const emit = defineEmits<{
  refresh: []
  upcoming: []
  move: [delta: number]
  'update:lecturerFilter': [value: string]
  'update:sortBy': [value: unknown]
  selectAll: []
  clearSelection: []
  exportCsv: [onlySelected: boolean]
  exportIcs: [onlySelected: boolean]
  resetFilters: []
  toggleSelect: [orderId: string, checked: boolean, shiftKey: boolean]
  choose: [orderId: string]
  edit: [orderId: string, title: string]
  delete: [orderId: string, title: string]
  loadMore: []
  historyToggle: []
  historyRetry: []
  historyPageChange: [delta: number]
}>()

const nextShiftKey = ref(false)
watch(selectMode, (enabled) => {
  if (!enabled) nextShiftKey.value = false
})

function handleOrderToggle(orderId: string, checked: boolean) {
  const shift = nextShiftKey.value
  nextShiftKey.value = false
  emit('toggleSelect', orderId, checked, shift)
}
</script>

<template>
  <UCard
    :class="[portalCardClass({ accent: 'peach' }), 'min-w-0 overflow-hidden rounded-2xl']"
    :ui="{ body: 'p-0 sm:p-0' }"
  >
    <OrderListHeader
      v-if="orderView === 'mine'"
      v-model:query="query"
      :receipt="receipt"
      :month="month"
      :month-label="monthLabel"
      :show-limit-notice="showLimitNotice"
      @refresh="emit('refresh')"
      @upcoming="emit('upcoming')"
      @move="emit('move', $event)"
    />
    <header v-else class="space-y-4 border-b border-hairline/80 surface-hero tone-peach p-5">
      <UAlert v-if="receipt" color="info" variant="subtle" role="status" :description="receipt" />
      <div class="flex items-center justify-between gap-3">
        <h2 class="font-display text-xl font-semibold tracking-tight">Alle bestätigten Aufträge</h2>
        <UButton
          color="primary"
          variant="soft"
          square
          icon="i-lucide-refresh-cw"
          class="size-11 justify-center rounded-full"
          aria-label="Bestätigte Aufträge aktualisieren"
          @click="emit('refresh')"
        />
      </div>
      <div class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto]">
        <SearchField
          v-model="query"
          label="Bestätigte Aufträge durchsuchen"
          placeholder="Titel oder Lehrkraft suchen"
        />
        <USelect
          v-if="hasBoardLecturers"
          :model-value="lecturerFilter"
          :items="lecturerFilterItems"
          value-key="value"
          label-key="label"
          aria-label="Lehrkraft filtern"
          @update:model-value="emit('update:lecturerFilter', String($event ?? 'all'))"
        />
      </div>
    </header>
    <div class="grid gap-2 border-b border-hairline/80 bg-surface-muted/25 px-5 py-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <USelect
            :model-value="sortBy"
            :items="sortByItems"
            value-key="value"
            label-key="label"
            aria-label="Aufträge sortieren"
            class="w-auto min-w-44"
            @update:model-value="emit('update:sortBy', $event)"
          />
          <UButton
            v-if="sortedOrders.length"
            size="sm"
            :color="selectMode ? 'primary' : 'neutral'"
            :variant="selectMode ? 'soft' : 'outline'"
            class="rounded-full"
            :aria-pressed="selectMode"
            @click="selectMode = !selectMode"
          >
            {{ selectMode ? 'Auswahl beenden' : 'Auswählen' }}
          </UButton>
          <UBadge v-if="refreshing" color="neutral" variant="outline">Aktualisiert …</UBadge>
        </div>
        <div
          v-if="sortedOrders.length && selectMode"
          class="flex flex-wrap items-center gap-2 text-xs"
          role="region"
          aria-label="Mehrfachauswahl für Aufträge"
        >
          <span class="font-medium text-muted-foreground tabular-nums">
            {{ selectedOrderIds.length }} ausgewählt
          </span>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="emit('selectAll')"
          >
            Alle auswählen
          </UButton>
          <UButton
            v-if="selectedOrderIds.length"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            @click="emit('clearSelection')"
          >
            Auswahl aufheben
          </UButton>
          <UButton
            v-if="selectedOrderIds.length"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="csvBusy"
            @click="emit('exportCsv', true)"
          >
            Auswahl CSV ({{ selectedOrderIds.length }})
          </UButton>
          <UButton
            v-if="selectedOrderIds.length"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="icsBusy"
            @click="emit('exportIcs', true)"
          >
            {{ icsBusy ? 'ICS lädt …' : `Auswahl ICS (${selectedOrderIds.length})` }}
          </UButton>
        </div>
      </div>
      <div v-if="activeOrderFilters.length" class="flex flex-wrap items-center gap-1.5">
        <UButton
          v-for="pill in activeOrderFilters"
          :key="pill.key"
          size="sm"
          color="neutral"
          variant="soft"
          trailing-icon="i-lucide-x"
          class="h-7 gap-1 rounded-full px-2.5 text-xs"
          @click="pill.clear()"
        >
          {{ pill.label }}
        </UButton>
        <UButton
          v-if="activeOrderFilters.length > 1"
          size="sm"
          color="neutral"
          variant="ghost"
          class="h-7 rounded-full px-2.5 text-xs"
          @click="emit('resetFilters')"
        >
          Filter zurücksetzen
        </UButton>
      </div>
      <UAlert v-if="csvNotice" color="info" variant="subtle" role="status" :description="csvNotice" />
      <UAlert v-if="listError" color="error" variant="subtle" role="alert" :description="listError" />
    </div>
    <AsyncState v-if="status" :state="status" @retry="emit('refresh')" />
    <AsyncState
      v-else-if="!sortedOrders.length"
      state="empty"
      message="Keine bestätigten Aufträge für diese Auswahl."
    />
    <ul v-else class="divide-y divide-hairline/80" @pointerdown.capture="nextShiftKey = $event.shiftKey">
      <li v-for="order in sortedOrders" :key="order.id" class="list-row-virtual flex items-center ps-3">
        <UCheckbox
          v-if="selectMode"
          class="shrink-0"
          :model-value="selectedOrderIds.includes(order.id)"
          :aria-label="order.title + ' auswählen'"
          @update:model-value="handleOrderToggle(order.id, $event === true)"
        />
        <UButton
          color="neutral"
          variant="ghost"
          :class="[
            'h-auto min-w-0 flex-1 justify-between rounded-none px-4 py-4 text-left whitespace-normal',
            selectedId === order.id && 'bg-primary/10 text-primary hover:bg-primary/15 hover:text-primary',
          ]"
          :aria-pressed="selectedId === order.id"
          @click="emit('choose', order.id)"
        >
          <span class="grid min-w-0 gap-0.5">
            <span class="min-w-0 font-medium wrap-anywhere">{{ order.title }}</span>
            <span
              v-if="orderView === 'all' && order.assigned_lecturers?.length"
              class="text-xs font-normal text-muted-foreground wrap-anywhere"
            >
              {{ order.assigned_lecturers.map((person) => person.name).join(', ') }}
            </span>
          </span>
          <UIcon name="i-lucide-chevron-right" class="size-4 shrink-0" aria-hidden="true" />
        </UButton>
        <div v-if="canManageJobs" class="flex shrink-0 items-center gap-1 pe-2">
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            square
            icon="i-lucide-pencil"
            class="size-8 justify-center rounded-full"
            :aria-label="`${order.title} bearbeiten`"
            @click.stop="emit('edit', order.id, order.title)"
          />
          <UButton
            v-if="hasJobDeleteAccess"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            icon="i-lucide-trash-2"
            class="size-8 justify-center rounded-full text-danger hover:bg-danger/10 hover:text-danger"
            :aria-label="`${order.title} löschen`"
            @click.stop="emit('delete', order.id, order.title)"
          />
        </div>
      </li>
    </ul>
    <div
      v-if="orderView === 'all' && (allHasMore || loadMoreError) && !status"
      class="grid justify-items-center gap-2 border-t border-hairline/80 p-4"
    >
      <UAlert
        v-if="loadMoreError"
        color="error"
        variant="subtle"
        role="alert"
        class="w-full"
        :description="loadMoreError"
      />
      <UButton
        v-if="allHasMore"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="loadingMore"
        @click="emit('loadMore')"
      >
        {{
          loadingMore
            ? 'Wird geladen …'
            : loadMoreError
              ? 'Erneut versuchen'
              : 'Weitere bestätigte Aufträge laden'
        }}
      </UButton>
    </div>
    <OrderHistorySection
      v-if="orderView === 'mine' && !status"
      :open="historyOpen"
      :can-manage-jobs="canManageJobs"
      :status="historyStatus"
      :rows="historyRows"
      :page="historyPage"
      :more="historyMore"
      @toggle="emit('historyToggle')"
      @retry="emit('historyRetry')"
      @page-change="emit('historyPageChange', $event)"
    />
  </UCard>
</template>
