<script setup lang="ts">
import { ref } from 'vue'
import type { NotificationItem } from '~/lib/notifications'
import type { NotificationAction } from '~/lib/notification-actions'

const props = defineProps<{ item: NotificationItem; time: string; internal: boolean; busy: boolean }>()
const emit = defineEmits<{ action: [value: NotificationAction]; open: [id: string] }>()
const appeal = ref(false),
  reason = ref('')
const labels = {
  available: 'Einspruch möglich',
  pending: 'Einspruch wird geprüft',
  approved: 'Einspruch angenommen',
  rejected: 'Einspruch abgelehnt',
}

function onRowClick(event: MouseEvent) {
  const target = event.target instanceof Element ? event.target : null
  if (target?.closest('button, a, input, textarea, select, form, label')) return
  if (!props.item.read_at) emit('open', props.item.id)
}

function onOpenClick() {
  if (!props.item.read_at) emit('open', props.item.id)
}

function onOpenAuxClick(event: MouseEvent) {
  if (event.button === 1 && !props.item.read_at) emit('open', props.item.id)
}
</script>
<template>
  <div class="flex items-start gap-3 py-4" :class="!item.read_at && 'cursor-pointer'" @click="onRowClick">
    <UIcon
      :name="item.read_at ? 'i-lucide-mail-open' : 'i-lucide-mail'"
      aria-hidden="true"
      class="mt-1 size-4 shrink-0"
      :class="item.read_at ? 'text-muted' : 'text-primary'"
    />
    <div class="min-w-0 flex-1 space-y-2 wrap-anywhere">
      <p class="text-sm" :class="{ 'font-semibold': !item.read_at }">
        {{ item.title || 'Benachrichtigung' }}
      </p>
      <p v-if="item.removal_reason" class="text-sm">{{ item.removal_reason }}</p>
      <div class="flex flex-wrap items-center gap-2 text-xs text-muted">
        <time :datetime="item.created_at" class="tabular-nums">{{ time }}</time>
        <span v-if="item.read_at">Gelesen</span>
        <UBadge v-else color="primary" variant="soft">Ungelesen</UBadge>
      </div>
      <template v-if="internal && item.appeal_status">
        <p class="text-sm">{{ labels[item.appeal_status] }} {{ item.appeal_decision_reason }}</p>
        <template v-if="item.appeal_status === 'available' && item.appeal_claim_id">
          <UButton
            v-if="!appeal"
            type="button"
            color="primary"
            variant="solid"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="appeal = true"
            >Einspruch einlegen</UButton
          >
          <UForm
            v-else
            :state="{ reason }"
            :loading-auto="false"
            class="grid gap-2 text-sm"
            @submit="$emit('action', { action: 'appeal', id: item.id, reason })"
          >
            <UFormField label="Einspruch begründen" required>
              <UTextarea
                v-model="reason"
                minlength="5"
                maxlength="1000"
                required
                :disabled="busy"
                class="w-full"
              />
            </UFormField>
            <div class="flex flex-wrap gap-2">
              <UButton
                type="submit"
                color="primary"
                variant="solid"
                size="sm"
                class="rounded-full"
                :disabled="busy || reason.trim().length < 5"
                >Einspruch senden</UButton
              >
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                :disabled="busy"
                @click="appeal = false"
                >Abbrechen</UButton
              >
            </div>
          </UForm>
        </template></template
      >
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="'href' in item && item.href"
          :to="item.href"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          @click="onOpenClick"
          @auxclick="onOpenAuxClick"
          >Öffnen</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('action', { action: 'mark', id: item.id })"
          >{{ item.read_at ? 'Als ungelesen markieren' : 'Als gelesen markieren' }}</UButton
        >
      </div>
    </div>
  </div>
</template>
