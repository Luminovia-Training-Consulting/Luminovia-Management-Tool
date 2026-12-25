<script setup lang="ts">
import { RouterLink } from 'vue-router'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { EnquiryInboxItem } from '~/composables/enquiries/useEnquiriesInboxBulk'
import { statuses } from '~/lib/enquiry-desk'
import { shortInstant } from '~/lib/review-command'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  visibleItems: readonly EnquiryInboxItem[]
  selectedIds: readonly string[]
  bulkBusy: boolean
  actorId: string
  assigningId: string
  unassignedOnly: boolean
}>()

const emit = defineEmits<{
  selectAll: []
  clearSelection: []
  openBulkAssign: []
  openBulkStatus: []
  openBulkNote: []
  toggleSelect: [rowId: string, checked: boolean]
  quickAssignSelf: [row: { id: string; version: number }]
}>()

function statusColor(value: keyof typeof statuses) {
  if (value === 'converted') return 'success'
  if (value === 'closed') return 'neutral'
  if (value === 'reviewing') return 'info'
  return 'warning'
}
</script>

<template>
  <div
    v-if="visibleItems.length"
    class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
    role="region"
    aria-label="Sammelaktionen für Anfragen"
  >
    <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
    <UButton
      size="sm"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="bulkBusy || selectedIds.length === visibleItems.length"
      @click="emit('selectAll')"
    >
      Alle auswählen
    </UButton>
    <UButton
      v-if="selectedIds.length"
      size="sm"
      color="neutral"
      variant="ghost"
      class="rounded-full"
      :disabled="bulkBusy"
      @click="emit('clearSelection')"
    >
      Auswahl aufheben
    </UButton>
    <template v-if="selectedIds.length">
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="bulkBusy"
        @click="emit('openBulkAssign')"
      >
        Zuständigkeit setzen
      </UButton>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="bulkBusy"
        @click="emit('openBulkStatus')"
      >
        Status ändern
      </UButton>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="bulkBusy"
        @click="emit('openBulkNote')"
      >
        Notiz ergänzen
      </UButton>
    </template>
  </div>
  <UCard
    v-if="visibleItems.length"
    :class="[portalCardClass({ accent: 'lilac' }), 'overflow-hidden rounded-2xl']"
    :ui="{ body: 'divide-y divide-hairline/80 p-0' }"
  >
    <div
      v-for="row in visibleItems"
      :key="row.id"
      class="list-row-virtual flex items-center gap-2 px-4 transition-colors hover:bg-surface-muted/60"
    >
      <UCheckbox
        class="shrink-0"
        :model-value="selectedIds.includes(row.id)"
        :disabled="bulkBusy"
        :aria-label="`${row.company_name} – ${row.topic} auswählen`"
        @update:model-value="emit('toggleSelect', row.id, $event === true)"
      />
      <RouterLink
        :to="'/enquiries/' + row.id"
        class="flex min-w-0 flex-1 flex-wrap justify-between gap-3 py-4"
      >
        <div class="grid min-w-0 gap-1 wrap-anywhere">
          <p class="text-sm text-muted">{{ row.company_name }}</p>
          <strong>{{ row.topic }}</strong>
          <span class="text-sm text-muted">{{ row.responsible_name || 'Nicht zugewiesen' }}</span>
        </div>
        <div class="flex flex-col items-start gap-1 sm:items-end">
          <UBadge :color="statusColor(row.status)" variant="subtle">{{ statuses[row.status] }}</UBadge>
          <time class="text-sm text-muted tabular-nums" :datetime="row.received_at">{{
            shortInstant(row.received_at)
          }}</time>
        </div>
      </RouterLink>
      <UButton
        v-if="!row.responsible_name && actorId"
        type="button"
        color="primary"
        variant="soft"
        size="sm"
        icon="i-lucide-user-check"
        class="shrink-0 rounded-full"
        :disabled="assigningId === row.id || bulkBusy"
        @click="emit('quickAssignSelf', row)"
      >
        <span class="hidden sm:inline">Mir zuweisen</span>
      </UButton>
    </div>
  </UCard>
  <AsyncState
    v-else
    state="empty"
    :message="
      unassignedOnly ? 'Keine nicht zugewiesenen Anfragen auf dieser Seite.' : 'Keine passenden Anfragen.'
    "
  />
</template>
