<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { chatArchiveSourceLabel, type StagedChatArchiveImport } from '~/composables/chat/useChatArchives'
import { formatDateTimeDe } from '~/lib/format-cache'

defineProps<{
  staged: StagedChatArchiveImport | null
  busy: boolean
  disabled?: boolean
  error: string
}>()

const emit = defineEmits<{
  'select-file': [file: File]
  confirm: []
  cancel: []
}>()
</script>

<template>
  <PortalDisclosure label="Archiv importieren (JSON)" content-class="grid gap-3">
    <p class="text-xs text-muted">
      Verwende eine signierte Archivdatei oder eine Verlaufsseite aus diesem Gespräch (maximal 2.000
      Nachrichten / 8 MiB). Importierte Nachrichten sind nur für dich im Archiv sichtbar.
    </p>

    <PortalFilePicker
      label="JSON-Archivdatei auswählen"
      accept=".json,application/json"
      :disabled="busy || disabled"
      @select="emit('select-file', $event)"
    />

    <p v-if="busy && !staged" role="status" class="text-xs text-muted">Datei wird geprüft …</p>

    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />

    <div v-if="staged" class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/40 p-3 text-sm">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <UBadge :color="staged.receipt.source === 'portal' ? 'success' : 'warning'" variant="subtle">
            {{ chatArchiveSourceLabel(staged.receipt.source) }}
          </UBadge>
          <UBadge color="neutral" variant="subtle" class="tabular-nums">
            {{ staged.receipt.message_count }} Nachrichten
          </UBadge>
        </div>
        <span class="text-xs text-muted tabular-nums">
          Exportiert: {{ formatDateTimeDe(staged.receipt.source_exported_at) }}
        </span>
      </div>

      <UAlert
        v-for="(warning, index) in staged.warnings"
        :key="index"
        color="warning"
        variant="subtle"
        role="status"
        :description="warning"
      />

      <div class="flex flex-wrap gap-2">
        <UButton
          type="button"
          color="primary"
          variant="solid"
          size="sm"
          icon="i-lucide-archive-restore"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :loading="busy"
          :disabled="busy || disabled"
          @click="emit('confirm')"
        >
          Privat im Archiv speichern
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('cancel')"
        >
          Abbrechen
        </UButton>
      </div>
    </div>
  </PortalDisclosure>
</template>
