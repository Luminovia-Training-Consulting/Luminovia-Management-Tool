<script setup lang="ts">
import { MAIL_STATUS_LABELS } from '~/composables/admin/useAdminMail'
import type { MailConfig, Protocol } from '~/lib/admin-mail'
import { formatDateTimeDe } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  protocols: Protocol[]
  config: MailConfig
  readOnly: boolean
  busy: boolean
  bulkBusy: boolean
  queueBusy: Protocol | undefined
  hasPendingDialog: boolean
}>()

const emit = defineEmits<{
  queueTest: [protocol: Protocol]
  promptTest: [protocol: Protocol, sendToSelf: boolean]
}>()
</script>

<template>
  <div class="grid min-w-0 gap-3 md:grid-cols-2">
    <UCard
      v-for="name in protocols"
      :key="name"
      :class="portalCardClass({ accent: 'lilac' })"
      :ui="{ body: 'grid min-w-0 gap-2 p-4 text-sm wrap-anywhere' }"
    >
      <strong class="font-display text-base font-semibold"
        >{{ name.toUpperCase() }} · {{ config[name].enabled ? 'Aktiv' : 'Inaktiv' }}</strong
      >
      <p v-if="config[name].host" class="tabular-nums">
        {{ config[name].host }} · {{ config[name].port }} · {{ config[name].security }}
      </p>
      <p class="text-muted">
        Zugangsdaten {{ config[name].credentials_configured ? 'hinterlegt' : 'fehlen' }}
      </p>
      <p v-if="config[name].last_test" class="text-muted tabular-nums">
        Letzter Test: {{ MAIL_STATUS_LABELS[config[name].last_test.status] }} ·
        {{ formatDateTimeDe(config[name].last_test.created_at) }}
        {{ config[name].last_test.error_code }}
      </p>
      <p v-if="!readOnly" class="text-xs text-muted">
        Hintergrundprüfung reiht einen Worker-Test ein; Sofortprüfung und Test-E-Mail laufen direkt.
      </p>
      <div v-if="!readOnly" class="flex flex-wrap gap-2">
        <UButton
          type="button"
          color="primary"
          variant="soft"
          size="sm"
          class="rounded-full"
          :disabled="
            !config[name].enabled ||
            !config[name].credentials_configured ||
            busy ||
            bulkBusy ||
            !!queueBusy ||
            hasPendingDialog
          "
          @click="emit('queueTest', name)"
          >{{ queueBusy === name ? 'Wird eingereiht …' : 'Hintergrundtest' }}</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="!config[name].enabled || busy || bulkBusy || !!queueBusy || hasPendingDialog"
          @click="emit('promptTest', name, false)"
          >Sofort prüfen</UButton
        >
        <UButton
          v-if="name === 'smtp'"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="!config[name].enabled || busy || bulkBusy || !!queueBusy || hasPendingDialog"
          @click="emit('promptTest', name, true)"
          >Test-E-Mail senden</UButton
        >
      </div>
    </UCard>
  </div>
</template>
