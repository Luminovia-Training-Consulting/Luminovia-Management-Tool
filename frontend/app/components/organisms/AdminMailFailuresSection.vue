<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  MAIL_KIND_FILTER_ITEMS,
  mailDeliveryKey,
  type MailKindFilter,
} from '~/composables/admin/useAdminMail'
import type { Delivery } from '~/lib/admin-mail'
import { formatDateTimeDe } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'

const failureSearch = defineModel<string>('search', { required: true })
const kindFilter = defineModel<MailKindFilter>('kindFilter', { required: true })

defineProps<{
  isInvitationQueryActive: boolean
  failed: Delivery[] | undefined
  visibleFailures: Delivery[]
  retryableVisible: Delivery[]
  selectedVisible: Delivery[]
  selectedRetryable: Delivery[]
  selectedKeys: ReadonlySet<string>
  allSelected: boolean
  busy: boolean
  bulkBusy: boolean
  hasPendingDialog: boolean
  canRetry: (item: Delivery) => boolean
}>()

const emit = defineEmits<{
  clearKindFilter: []
  exportCsv: []
  exportJson: []
  selectAllVisible: []
  selectAllRetryable: []
  clearSelection: []
  bulkRetry: []
  toggleSelect: [item: Delivery]
  openRetry: [item: Delivery]
  reload: []
}>()
</script>

<template>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div class="flex flex-wrap items-center gap-2">
      <h3 class="font-display text-lg font-semibold tracking-tight">Zustellprobleme</h3>
      <UBadge v-if="isInvitationQueryActive && kindFilter === 'invitation'" color="info" variant="subtle">
        Filter: Einladungen
      </UBadge>
      <UButton
        v-if="kindFilter !== 'all' || isInvitationQueryActive"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        icon="i-lucide-x"
        class="rounded-full"
        @click="emit('clearKindFilter')"
      >
        Filter aufheben
      </UButton>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <SearchField
        v-model="failureSearch"
        class="w-full sm:w-56"
        label="Zustellprobleme durchsuchen"
        placeholder="Empfänger oder Fehlercode"
      />
      <USelect
        v-model="kindFilter"
        :items="MAIL_KIND_FILTER_ITEMS"
        value-key="value"
        label-key="label"
        class="w-full sm:w-48"
        aria-label="Zustellprobleme filtern"
      />
      <UButton
        v-if="visibleFailures.length"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy || bulkBusy"
        @click="emit('exportCsv')"
      >
        CSV{{ selectedVisible.length ? ` (${selectedVisible.length})` : '' }}
      </UButton>
      <UButton
        v-if="visibleFailures.length"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy || bulkBusy"
        @click="emit('exportJson')"
      >
        JSON{{ selectedVisible.length ? ` (${selectedVisible.length})` : '' }}
      </UButton>
    </div>
  </div>
  <div
    v-if="visibleFailures.length"
    class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
  >
    <span class="font-medium tabular-nums">{{ selectedVisible.length }} ausgewählt</span>
    <UButton
      v-if="!allSelected"
      type="button"
      size="sm"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="busy || bulkBusy"
      @click="emit('selectAllVisible')"
    >
      Alle auswählen
    </UButton>
    <UButton
      v-if="retryableVisible.length && selectedRetryable.length < retryableVisible.length"
      type="button"
      size="sm"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="busy || bulkBusy"
      @click="emit('selectAllRetryable')"
    >
      Alle wiederholbaren auswählen
    </UButton>
    <UButton
      v-if="selectedVisible.length"
      type="button"
      size="sm"
      color="neutral"
      variant="ghost"
      class="rounded-full"
      :disabled="busy || bulkBusy"
      @click="emit('clearSelection')"
    >
      Auswahl aufheben
    </UButton>
    <UButton
      v-if="selectedRetryable.length"
      type="button"
      size="sm"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="busy || bulkBusy || hasPendingDialog"
      @click="emit('bulkRetry')"
    >
      {{ bulkBusy ? 'Wird erneut gesendet …' : `Auswahl erneut senden (${selectedRetryable.length})` }}
    </UButton>
  </div>
  <AsyncState v-if="!failed" state="unavailable" @retry="emit('reload')" />
  <template v-else>
    <p v-if="!visibleFailures.length" class="text-sm text-muted">Keine Zustellprobleme gemeldet.</p>
    <UCard
      v-for="item in visibleFailures"
      :key="mailDeliveryKey(item)"
      :class="['list-row-virtual', portalCardClass({ accent: 'pink' })]"
      :ui="{ body: 'grid min-w-0 gap-2 p-4 text-sm wrap-anywhere' }"
    >
      <div class="flex flex-wrap items-start gap-2.5">
        <UCheckbox
          :model-value="selectedKeys.has(mailDeliveryKey(item))"
          :disabled="busy || bulkBusy"
          :aria-label="'Zustellung auswählen: ' + (item.recipient || 'Kursnachricht')"
          class="mt-0.5 shrink-0"
          @update:model-value="emit('toggleSelect', item)"
        />
        <div class="grid min-w-0 flex-1 gap-1">
          <strong
            >{{ item.kind === 'invitation' ? 'Einladung' : 'Kursnachricht' }} ·
            {{ item.status === 'uncertain' ? 'Zustellung unklar' : 'Fehlgeschlagen' }}</strong
          >
          <p class="tabular-nums">
            {{ item.recipient }} · {{ formatDateTimeDe(item.failed_at) }} {{ item.error_code }}
          </p>
        </div>
      </div>
      <UButton
        v-if="canRetry(item)"
        type="button"
        color="neutral"
        variant="outline"
        class="justify-self-start rounded-full"
        :disabled="hasPendingDialog || busy || bulkBusy"
        @click="emit('openRetry', item)"
        >Zustellung erneut anfordern</UButton
      >
    </UCard>
  </template>
</template>
