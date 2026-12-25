<script setup lang="ts">
import { computed } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import {
  CUSTOMER_DRAFT_MAX_CHARS,
  type CustomerDraftAnalysis,
} from '~/composables/admin/useAdminCustomerWizard'

const props = defineProps<{
  draft: string
  analysis: CustomerDraftAnalysis
  busy: boolean
}>()

const emit = defineEmits<{
  'update:draft': [value: string]
  selectFile: [file: File]
  format: []
}>()

const sizeLabel = computed(() =>
  props.analysis.overLimit
    ? 'Limit überschritten'
    : props.analysis.sizeTone === 'warning'
      ? 'Nahe am Limit'
      : 'OK',
)
</script>

<template>
  <div class="grid gap-3">
    <PortalFilePicker
      label="JSON-Entwurf auswählen und prüfen"
      accept=".json,application/json"
      :disabled="busy"
      @select="emit('selectFile', $event)"
    />

    <div class="grid gap-2 rounded-xl border border-hairline bg-surface-muted/30 p-3">
      <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
        <span class="font-medium">Payload-Größe</span>
        <div class="flex flex-wrap items-center gap-2">
          <span class="text-muted tabular-nums">
            {{ analysis.charCount.toLocaleString('de-DE') }} /
            {{ CUSTOMER_DRAFT_MAX_CHARS.toLocaleString('de-DE') }} Zeichen
          </span>
          <UBadge :color="analysis.sizeTone" variant="soft" size="sm">{{ sizeLabel }}</UBadge>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="xs"
            icon="i-lucide-braces"
            class="rounded-full"
            :disabled="busy || !analysis.parsedObject"
            @click="emit('format')"
          >
            JSON formatieren
          </UButton>
        </div>
      </div>
      <UProgress :model-value="analysis.sizePercent" :max="100" :color="analysis.sizeTone" size="sm" />
    </div>

    <UFormField
      label="JSON-Entwurf (Expertenmodus)"
      description="Änderungen werden direkt mit dem Assistenten synchronisiert. Alle Schema-Felder bleiben erhalten."
    >
      <UTextarea
        id="wl-json-draft"
        :model-value="draft"
        :rows="16"
        :maxlength="CUSTOMER_DRAFT_MAX_CHARS"
        spellcheck="false"
        class="w-full font-mono text-xs"
        :disabled="busy"
        @update:model-value="emit('update:draft', String($event ?? ''))"
      />
    </UFormField>

    <UAlert
      v-if="analysis.syntaxError"
      color="error"
      variant="subtle"
      icon="i-lucide-alert-circle"
      role="alert"
      :description="analysis.syntaxError"
    />
    <UAlert
      v-else-if="analysis.schemaIssue"
      color="warning"
      variant="subtle"
      icon="i-lucide-alert-triangle"
      role="alert"
      :description="analysis.schemaIssue"
    />
    <UAlert
      v-else-if="analysis.validated"
      color="success"
      variant="subtle"
      icon="i-lucide-check-circle-2"
      role="status"
      description="JSON formal gültig."
    />
  </div>
</template>
