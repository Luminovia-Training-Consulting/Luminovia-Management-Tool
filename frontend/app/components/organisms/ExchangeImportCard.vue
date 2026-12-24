<script setup lang="ts">
import { computed } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import type { Access } from '~/lib/exchange-review'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  access: Access
  locked: boolean
  busy: 'read' | 'check' | 'import' | ''
  issue?: ExchangeDiagnostic
  entryCount: number
  complete: number
  commitCount: number
}>()

const company = defineModel<string>('company', { required: true })

defineEmits<{
  files: [files: File[]]
  check: []
  reset: []
  applyCompanyAll: []
}>()

const companyItems = computed<PortalSelectItem[]>(() => [
  selectItem(
    props.access.scope === 'staff' ? 'Ohne Unternehmen (nur freie Kurse)' : 'Unternehmen wählen',
    '',
  ),
  ...props.access.companies.map((c) => selectItem(c.name, c.id)),
])
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'grid min-w-0 gap-4' }">
    <h3 class="flex items-center gap-2 font-display text-lg font-semibold tracking-tight">
      <UIcon name="i-lucide-file-up" class="size-5 text-tone" aria-hidden="true" />JSON importieren
    </h3>
    <div class="grid min-w-0 gap-2">
      <FieldLabel label="Zielunternehmen">
        <USelect
          :model-value="toSelectValue(company)"
          :items="companyItems"
          value-key="value"
          label-key="label"
          :disabled="locked"
          class="w-full"
          @update:model-value="company = fromSelectValue($event)"
        />
      </FieldLabel>
      <div v-if="entryCount && !locked && (access.scope === 'staff' || company)" class="flex flex-wrap gap-2">
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          @click="$emit('applyCompanyAll')"
        >
          Unternehmen für alle übernehmen
        </UButton>
      </div>
    </div>
    <PortalFilePicker
      label="Kursdateien auswählen"
      accept=".json,.zip"
      multiple
      :disabled="locked"
      @files="$emit('files', $event)"
    />
    <p class="text-sm text-muted-foreground">
      Bis zu 120 JSON-Dateien oder ZIP-Archive mit insgesamt 128 MiB. Eingebettete PDF-Anhänge werden beim
      JSON-Import übersprungen.
    </p>
    <UAlert
      v-if="busy"
      color="info"
      variant="soft"
      role="status"
      icon="i-lucide-loader-circle"
      :ui="{ icon: 'motion-safe:animate-spin' }"
      :description="
        busy === 'read'
          ? 'Dateien werden geprüft …'
          : busy === 'check'
            ? 'Vorhandene Kurse werden abgeglichen …'
            : 'Import läuft …'
      "
    />
    <TransferDiagnostic v-if="issue" :issue="issue" />
    <div v-if="entryCount" class="grid gap-3 border-t border-hairline/80 pt-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-sm font-medium tabular-nums" role="status">
          {{ entryCount }} {{ entryCount === 1 ? 'Eintrag' : 'Einträge' }} · {{ complete }} importiert ·
          {{ commitCount }} ausgewählt
        </span>
        <div class="flex flex-wrap items-center gap-2">
          <UButton
            v-if="!locked"
            color="primary"
            variant="soft"
            size="sm"
            icon="i-lucide-refresh-cw"
            class="rounded-full"
            @click="$emit('check')"
          >
            Erneut abgleichen
          </UButton>
          <UButton
            v-if="busy === 'read' || busy === 'check'"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            @click="$emit('reset')"
          >
            Abbrechen
          </UButton>
        </div>
      </div>
      <progress
        v-if="complete + commitCount > 0"
        :value="complete"
        :max="complete + commitCount"
        aria-label="Importfortschritt"
        class="h-2 w-full appearance-none overflow-hidden rounded-full bg-secondary [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-tone [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-secondary [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-tone"
      />
    </div>
  </UCard>
</template>
