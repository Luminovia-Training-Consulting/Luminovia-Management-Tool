<script setup lang="ts">
import PdfPreviewFrame from '~/components/molecules/PdfPreviewFrame.vue'
import type { IntakeDecision, IntakeRow } from '~/lib/finance-ledger-schema'

const bulkOpen = defineModel<boolean>('bulkOpen', { required: true })
const bulkReason = defineModel<string>('bulkReason', { required: true })
const bulkConfirmed = defineModel<boolean>('bulkConfirmed', { required: true })

defineProps<{
  bulkAction: IntakeDecision
  selectedPendingCount: number
  canConfirmBulk: boolean
  busy: boolean
  previewOpen: boolean
  previewRow: IntakeRow | null
  previewTitle: string
  previewUrl: string
  previewError: string
  previewBusy: boolean
}>()

const emit = defineEmits<{
  confirmBulk: []
  closePreview: [open: boolean]
  downloadPdf: [row: IntakeRow]
}>()
</script>

<template>
  <UModal
    :open="bulkOpen"
    :title="bulkAction === 'approve' ? 'Eingangsrechnungen freigeben' : 'Eingangsrechnungen ablehnen'"
    :description="`${selectedPendingCount} ausgewählte Eingangsrechnung(en)`"
    :dismissible="!busy"
    @update:open="!busy && (bulkOpen = $event)"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <label class="grid gap-1 font-medium">
          Begründung (bei Ablehnung oder Abweichung mindestens 5 Zeichen)
          <UTextarea v-model="bulkReason" maxlength="1000" :disabled="busy" />
        </label>
        <UCheckbox
          v-model="bulkConfirmed"
          :disabled="busy"
          label="PDF und Beträge der ausgewählten Rechnungen geprüft"
        />
      </div>
    </template>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="bulkOpen = false"
        >
          Abbrechen
        </UButton>
        <UButton
          :color="bulkAction === 'reject' ? 'error' : 'primary'"
          variant="solid"
          class="rounded-full"
          :disabled="!canConfirmBulk"
          @click="emit('confirmBulk')"
        >
          {{ bulkAction === 'approve' ? 'Jetzt freigeben' : 'Jetzt ablehnen' }}
        </UButton>
      </div>
    </template>
  </UModal>

  <UModal
    :open="previewOpen"
    :title="previewTitle || 'PDF-Vorschau'"
    description="Dokumentvorschau der ausgewählten Eingangsrechnung."
    :ui="{
      content: 'max-h-[min(92dvh,56rem)] w-[min(72rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto',
    }"
    @update:open="emit('closePreview', $event)"
  >
    <template #body>
      <div class="grid gap-3">
        <UAlert v-if="previewError" color="error" variant="soft" role="alert" :title="previewError" />
        <p v-else-if="previewBusy" role="status" class="py-12 text-center text-sm text-muted">
          PDF-Vorschau wird geladen …
        </p>
        <!-- Omit sandbox because browsers disable their native PDF viewer inside sandboxed iframes; only verified %PDF- blobs reach this frame. -->
        <PdfPreviewFrame
          v-else-if="previewUrl"
          :src="previewUrl"
          :title="previewTitle"
          download-label="PDF herunterladen"
          fallback-message="Dein Browser unterstützt keine eingebettete PDF-Vorschau. Bitte lade die Datei herunter."
          height-class="h-[72dvh]"
          @download="previewRow && emit('downloadPdf', previewRow)"
        />
      </div>
    </template>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton
          v-if="previewError && previewRow && !previewBusy"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="emit('downloadPdf', previewRow)"
        >
          PDF herunterladen
        </UButton>
        <UButton color="primary" variant="solid" class="rounded-full" @click="emit('closePreview', false)">
          Schließen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
