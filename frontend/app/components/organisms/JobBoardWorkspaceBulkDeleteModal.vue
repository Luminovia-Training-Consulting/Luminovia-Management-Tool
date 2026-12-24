<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { Offer } from '~/lib/job-board'

type BulkDeleteStatusItem = {
  offer: Offer
  status: 'pending' | 'blocked' | 'deleted' | 'denied' | 'failed'
}

defineProps<{
  open: boolean
  busy: boolean
  loading: boolean
  error: string
  items: BulkDeleteStatusItem[]
  confirmableCount: number
  canConfirm: boolean
}>()

const ack = defineModel<boolean>('ack', { required: true })
const confirmText = defineModel<string>('confirmText', { required: true })

const emit = defineEmits<{
  close: []
  confirm: []
}>()
</script>
<template>
  <UModal
    :open="open"
    :dismissible="!busy"
    :close="!busy"
    :ui="{ content: 'max-h-[90dvh] max-w-3xl w-[min(46rem,calc(100%-2rem))]' }"
    title="Aufträge endgültig löschen"
    description="Prüfung und schrittweise Entfernung ungebuchter Aufträge (Entwurf, veröffentlicht oder archiviert)."
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <div class="grid gap-4 text-sm">
        <AsyncState v-if="loading" state="loading" />
        <template v-else>
          <UAlert v-if="error" color="warning" variant="subtle" role="status" :title="error" />
          <ul class="grid max-h-60 gap-2 overflow-y-auto">
            <li
              v-for="item in items"
              :key="item.offer.id"
              class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3"
            >
              <span class="min-w-0 font-medium wrap-anywhere">{{ item.offer.title }}</span>
              <UBadge
                :color="
                  item.status === 'pending' ? 'warning' : item.status === 'deleted' ? 'success' : 'error'
                "
                variant="subtle"
                :label="
                  item.status === 'pending'
                    ? 'Löschbar'
                    : item.status === 'deleted'
                      ? 'Gelöscht'
                      : item.status === 'blocked'
                        ? 'Blockiert'
                        : item.status === 'denied'
                          ? 'Kein Zugriff'
                          : 'Fehlgeschlagen'
                "
              />
            </li>
          </ul>
          <div v-if="confirmableCount" class="grid gap-3">
            <UAlert
              color="error"
              variant="subtle"
              role="alert"
              :title="`${confirmableCount} ${confirmableCount === 1 ? 'Auftrag wird' : 'Aufträge werden'} unwiderruflich gelöscht.`"
            />
            <UCheckbox
              :model-value="ack"
              :disabled="busy"
              label="Ich verstehe, dass diese Löschung unwiderruflich ist."
              @update:model-value="ack = $event === true"
            />
            <label class="grid gap-1 text-xs text-muted-foreground">
              Zur Bestätigung DELETE eingeben
              <UInput
                v-model="confirmText"
                placeholder="DELETE"
                autocomplete="off"
                autocapitalize="off"
                :spellcheck="false"
                :disabled="busy"
                class="w-full"
              />
            </label>
          </div>
          <UAlert
            v-else
            color="info"
            variant="subtle"
            role="status"
            title="Keiner der ausgewählten Aufträge ist derzeit löschbar."
          />
        </template>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          :disabled="busy"
          label="Schließen"
          @click="emit('close')"
        />
        <UButton
          v-if="confirmableCount"
          type="button"
          color="error"
          variant="solid"
          :disabled="!canConfirm"
          :label="`${confirmableCount} endgültig löschen`"
          @click="emit('confirm')"
        />
      </div>
    </template>
  </UModal>
</template>
