<script setup lang="ts">
import { supportStatusBadge, type SupportInboxItem } from '~/composables/support/useSupportInbox'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { PortalSelectItem } from '~/lib/select-items'
import { availableStatusTargets, categories, priorities, states, type Desk } from '~/lib/support'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  ctx: Desk
  base: string
  appliedSearch: string
  appliedStatus: string
  items: readonly SupportInboxItem[]
  selectedIds: ReadonlySet<string>
  canBulkManage: boolean
  canAssignSelf: boolean
  isAssignedToMe: (item: SupportInboxItem) => boolean
  priorityItems: readonly PortalSelectItem[]
  busy: boolean
  bulkBusy: boolean
  triageBusyId: string
}>()

const emit = defineEmits<{
  toggleSelect: [id: string]
  assignToMe: [item: SupportInboxItem]
  changePriority: [item: SupportInboxItem, value: string | undefined]
  openTriageStatus: [item: SupportInboxItem]
}>()
</script>

<template>
  <UCard
    :class="[
      'overflow-hidden transition-opacity',
      portalCardClass({ accent: 'pink' }),
      { 'opacity-60': busy || bulkBusy },
    ]"
    :ui="{ body: 'p-0' }"
    :aria-busy="busy || bulkBusy"
  >
    <ul class="divide-y divide-hairline/80">
      <li
        v-for="item in items"
        :key="item.id"
        class="list-row-virtual flex flex-wrap items-center gap-2 pe-3"
      >
        <UCheckbox
          v-if="canBulkManage"
          :model-value="selectedIds.has(item.id)"
          :disabled="bulkBusy"
          :aria-label="'Ticket auswählen: ' + item.title"
          class="ms-4 shrink-0"
          @update:model-value="emit('toggleSelect', item.id)"
        />
        <UButton
          :to="{
            path: base + '/' + item.id,
            query: { q: appliedSearch || undefined, status: appliedStatus },
          }"
          color="neutral"
          variant="ghost"
          class="h-auto min-w-52 flex-1 justify-start rounded-none p-4 text-left whitespace-normal"
        >
          <span class="grid min-w-0 flex-1 gap-1 wrap-anywhere"
            ><strong class="font-display">{{ item.title }}</strong>
            <span class="text-xs font-normal text-muted tabular-nums"
              >{{ item.requester_name }} · {{ categories[item.category] }} · {{ priorities[item.priority] }} ·
              {{ formatDateTimeDe(item.updated_at) }}</span
            >
            <span v-if="ctx.staff && item.assigned_name" class="text-xs text-muted">{{
              item.assigned_name
            }}</span> </span
          ><UBadge
            :color="supportStatusBadge(item.status).color"
            :variant="supportStatusBadge(item.status).variant"
            >{{ states[item.status] }}</UBadge
          >
        </UButton>
        <div
          v-if="canBulkManage"
          class="flex flex-wrap items-center gap-1.5 ps-4 pb-3 sm:ps-0 sm:pb-0"
          role="group"
          :aria-label="'Schnellbearbeitung: ' + item.title"
        >
          <UButton
            v-if="canAssignSelf && !isAssignedToMe(item)"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-user-check"
            class="rounded-full"
            :disabled="bulkBusy || Boolean(triageBusyId)"
            @click="emit('assignToMe', item)"
          >
            Mir zuweisen
          </UButton>
          <USelect
            :model-value="item.priority"
            :items="[...priorityItems]"
            value-key="value"
            label-key="label"
            :disabled="bulkBusy || Boolean(triageBusyId)"
            :aria-label="'Priorität ändern: ' + item.title"
            class="min-h-0 h-8 w-28 text-xs"
            @update:model-value="emit('changePriority', item, $event ? String($event) : undefined)"
          />
          <UButton
            v-if="availableStatusTargets(ctx, item).length"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="bulkBusy || Boolean(triageBusyId)"
            @click="emit('openTriageStatus', item)"
          >
            Status
          </UButton>
        </div>
      </li>
    </ul>
  </UCard>
</template>
