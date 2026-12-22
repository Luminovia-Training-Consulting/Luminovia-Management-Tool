<script setup lang="ts">
import NotificationRow from '~/components/molecules/NotificationRow.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import type { NotificationItem } from '~/lib/notifications'
import type { NotificationAction } from '~/lib/notification-actions'

defineProps<{
  groups: { label: string; rows: { item: NotificationItem; time: string }[] }[]
  emptyMessage: string
  internal: boolean
  busy: boolean
  hasMore: boolean
}>()

const emit = defineEmits<{
  action: [value: NotificationAction]
  loadMore: []
}>()
</script>
<template>
  <AsyncState v-if="!groups.length" state="empty" :message="emptyMessage" />
  <section v-for="group in groups" :key="group.label">
    <h3 class="font-display text-sm font-semibold text-muted-foreground">{{ group.label }}</h3>
    <ul class="divide-y divide-hairline/80">
      <NotificationRow
        v-for="row in group.rows"
        :key="row.item.id"
        :item="row.item"
        :time="row.time"
        :internal="internal"
        :busy="busy"
        @action="emit('action', $event)"
      />
    </ul>
  </section>
  <Button v-if="hasMore" variant="outline" shape="pill" :disabled="busy" @click="emit('loadMore')"
    >Weitere laden</Button
  >
</template>
