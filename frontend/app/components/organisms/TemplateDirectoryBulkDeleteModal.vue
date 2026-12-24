<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { templateName, type CourseTemplate } from '~/lib/template-library'
import type { TemplatePlan } from '~/lib/template-removal'

interface BulkDeleteItem {
  row: CourseTemplate
  plan?: TemplatePlan
  linkedCount: number
  status: 'pending' | 'blocked' | 'deleted' | 'denied' | 'failed'
}

const props = defineProps<{
  open: boolean
  loading: boolean
  saving: boolean
  items: readonly BulkDeleteItem[]
  notice: string
}>()

const emit = defineEmits<{
  close: []
  confirm: [acknowledged: boolean, confirmText: string]
}>()

const bulkAck = ref(false)
const bulkConfirmText = ref('')

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      bulkAck.value = false
      bulkConfirmText.value = ''
    }
  },
)

const confirmableBulkItems = computed(() =>
  props.items.filter((item) => item.status === 'pending' && item.plan),
)
const canConfirmBulk = computed(
  () =>
    !props.loading &&
    !props.saving &&
    confirmableBulkItems.value.length > 0 &&
    bulkAck.value &&
    bulkConfirmText.value.trim() === 'DELETE',
)

function onConfirm() {
  if (!canConfirmBulk.value) return
  emit('confirm', bulkAck.value, bulkConfirmText.value)
}
</script>

<template>
  <UModal
    :open="open"
    :dismissible="!saving"
    :close="!saving"
    title="Kursvorlagen endgültig löschen"
    description="Prüfung verknüpfter Durchführungen und schrittweise Löschung."
    :ui="{ content: 'max-h-[90dvh] w-[min(46rem,calc(100%-2rem))] max-w-none' }"
    @update:open="!$event && !saving && emit('close')"
  >
    <template #body>
      <div class="grid gap-4 text-sm">
        <AsyncState v-if="loading" state="loading" variant="rows" :count="3" />
        <template v-else>
          <UAlert v-if="notice" color="warning" variant="subtle" role="status" :title="notice" />
          <ul class="grid max-h-60 gap-2 overflow-y-auto">
            <li
              v-for="item in items"
              :key="item.row.id"
              class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3"
            >
              <div class="min-w-0">
                <p class="font-medium wrap-anywhere">{{ templateName(item.row) }}</p>
                <p v-if="item.linkedCount > 0" class="text-xs text-muted-foreground">
                  {{ item.linkedCount }} verknüpfte Durchführung(en) verhindern die Löschung.
                </p>
              </div>
              <UBadge
                :color="
                  item.status === 'pending' ? 'warning' : item.status === 'deleted' ? 'success' : 'error'
                "
                variant="subtle"
              >
                {{
                  item.status === 'pending'
                    ? 'Löschbar'
                    : item.status === 'deleted'
                      ? 'Gelöscht'
                      : item.status === 'blocked'
                        ? 'Blockiert'
                        : item.status === 'denied'
                          ? 'Kein Zugriff'
                          : 'Fehlgeschlagen'
                }}
              </UBadge>
            </li>
          </ul>
          <div v-if="confirmableBulkItems.length" class="grid gap-3">
            <UAlert
              color="error"
              variant="subtle"
              role="alert"
              :title="`${confirmableBulkItems.length} ${confirmableBulkItems.length === 1 ? 'Vorlage wird' : 'Vorlagen werden'} unwiderruflich gelöscht.`"
            />
            <UCheckbox
              :model-value="bulkAck"
              :disabled="saving"
              label="Ich verstehe, dass diese Löschung unwiderruflich ist."
              @update:model-value="bulkAck = $event === true"
            />
            <label class="grid gap-1 text-xs text-muted-foreground">
              Zur Bestätigung DELETE eingeben
              <UInput
                :model-value="bulkConfirmText"
                placeholder="DELETE"
                autocomplete="off"
                autocapitalize="off"
                :spellcheck="false"
                :disabled="saving"
                class="w-full"
                @update:model-value="bulkConfirmText = String($event ?? '')"
              />
            </label>
          </div>
          <UAlert
            v-else
            color="info"
            variant="subtle"
            role="status"
            title="Keine der ausgewählten Vorlagen ist derzeit löschbar."
          />
        </template>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton type="button" color="neutral" variant="outline" :disabled="saving" @click="emit('close')"
          >Schließen</UButton
        >
        <UButton
          v-if="confirmableBulkItems.length"
          type="button"
          color="error"
          variant="solid"
          :disabled="!canConfirmBulk"
          @click="onConfirm"
        >
          {{ confirmableBulkItems.length }} endgültig löschen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
