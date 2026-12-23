<script setup lang="ts">
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import NotificationRow from '~/components/molecules/NotificationRow.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import type { NotificationItem } from '~/lib/notifications'
import type { NotificationAction } from '~/lib/notification-actions'

defineProps<{
  groups: { label: string; rows: { item: NotificationItem; time: string }[] }[]
  emptyMessage: string
  internal: boolean
  busy: boolean
  hasMore: boolean
  selectedIds: ReadonlySet<string>
}>()

const emit = defineEmits<{
  toggleSelect: [id: string]
  action: [value: NotificationAction]
  loadMore: []
}>()
</script>
<template>
  <AsyncState v-if="!groups.length" state="empty" :message="emptyMessage" />
  <section v-for="group in groups" :key="group.label">
    <h3 class="font-display text-sm font-semibold text-muted-foreground">{{ group.label }}</h3>
    <ul class="divide-y divide-hairline/80">
      <div
        v-for="row in group.rows"
        :key="row.item.id"
        role="presentation"
        class="list-row-virtual flex items-start gap-2"
      >
        <Checkbox
          :model-value="selectedIds.has(row.item.id)"
          :disabled="busy"
          :aria-label="'Benachrichtigung auswählen: ' + (row.item.title || 'Benachrichtigung')"
          class="mt-1.5 shrink-0"
          @update:model-value="emit('toggleSelect', row.item.id)"
        />
        <NotificationRow
          class="min-w-0 flex-1"
          :item="row.item"
          :time="row.time"
          :internal="internal"
          :busy="busy"
          @action="emit('action', $event)"
        />
      </div>
    </ul>
  </section>
  <InfiniteSentinel v-if="hasMore && !busy" @visible="emit('loadMore')" />
</template>
