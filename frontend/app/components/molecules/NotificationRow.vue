<script setup lang="ts">
import { Mail, MailOpen } from 'lucide-vue-next'
import Badge from '~/components/ui/Badge.vue'
import type { NotificationItem } from '~/lib/notifications'
defineProps<{ item: NotificationItem; time: string }>()
</script>

<template>
  <li class="flex items-start gap-3 py-4">
    <component
      :is="item.read_at ? MailOpen : Mail"
      aria-hidden="true"
      class="mt-1 size-4 shrink-0"
      :class="item.read_at ? 'text-muted-foreground' : 'text-primary'"
    />
    <div class="min-w-0 flex-1">
      <p class="wrap-anywhere text-sm" :class="{ 'font-semibold': !item.read_at }">{{ item.title }}</p>
      <div class="mt-1 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <time :datetime="item.created_at">{{ time }}</time>
        <span v-if="item.read_at">Gelesen</span>
        <Badge v-else>Ungelesen</Badge>
      </div>
    </div>
  </li>
</template>
