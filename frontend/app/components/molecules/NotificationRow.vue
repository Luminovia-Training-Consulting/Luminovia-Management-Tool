<script setup lang="ts">
import { Mail, MailOpen } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import { ref } from 'vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import type { NotificationItem } from '~/lib/notifications'
import type { NotificationAction } from '~/lib/notification-actions'
defineProps<{ item: NotificationItem; time: string; internal: boolean; busy: boolean }>()
defineEmits<{ action: [value: NotificationAction]; open: [id: string] }>()
const appeal = ref(false),
  reason = ref('')
const labels = {
  available: 'Einspruch möglich',
  pending: 'Einspruch wird geprüft',
  approved: 'Einspruch angenommen',
  rejected: 'Einspruch abgelehnt',
}
</script>
<template>
  <div class="flex items-start gap-3 py-4">
    <component
      :is="item.read_at ? MailOpen : Mail"
      aria-hidden="true"
      class="mt-1 size-4 shrink-0"
      :class="item.read_at ? 'text-muted-foreground' : 'text-primary'"
    />
    <div class="min-w-0 flex-1 space-y-2 wrap-anywhere">
      <p class="text-sm" :class="{ 'font-semibold': !item.read_at }">
        {{ item.title || 'Benachrichtigung' }}
      </p>
      <p v-if="item.removal_reason" class="text-sm">{{ item.removal_reason }}</p>
      <div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <time :datetime="item.created_at" class="tabular-nums">{{ time }}</time>
        <span v-if="item.read_at">Gelesen</span><Badge v-else>Ungelesen</Badge>
      </div>
      <template v-if="internal && item.appeal_status">
        <p class="text-sm">{{ labels[item.appeal_status] }} {{ item.appeal_decision_reason }}</p>
        <template v-if="item.appeal_status === 'available' && item.appeal_claim_id">
          <Button v-if="!appeal" size="sm" shape="pill" :disabled="busy" @click="appeal = true"
            >Einspruch einlegen</Button
          >
          <form
            v-else
            class="grid gap-2 text-sm"
            @submit.prevent="$emit('action', { action: 'appeal', id: item.id, reason })"
          >
            <label class="grid gap-1 text-sm font-medium"
              >Einspruch begründen<Textarea
                v-model="reason"
                minlength="5"
                maxlength="1000"
                required
                :disabled="busy"
            /></label>
            <div class="flex flex-wrap gap-2">
              <Button type="submit" size="sm" shape="pill" :disabled="busy || reason.trim().length < 5"
                >Einspruch senden</Button
              >
              <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="appeal = false"
                >Abbrechen</Button
              >
            </div>
          </form>
        </template></template
      >
      <div class="flex flex-wrap gap-2">
        <Button v-if="'href' in item && item.href" variant="outline" size="sm" shape="pill" as-child
          ><RouterLink :to="item.href" @click="$emit('open', item.id)">Öffnen</RouterLink></Button
        >
        <Button
          variant="ghost"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="$emit('action', { action: 'mark', id: item.id })"
          >{{ item.read_at ? 'Als ungelesen markieren' : 'Als gelesen markieren' }}</Button
        >
      </div>
    </div>
  </div>
</template>
