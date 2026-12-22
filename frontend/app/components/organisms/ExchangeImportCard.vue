<script setup lang="ts">
import { FileUp, LoaderCircle, RefreshCw } from 'lucide-vue-next'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import type { Access } from '~/lib/exchange-review'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'

defineProps<{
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
}>()
</script>

<template>
  <Card class="grid min-w-0 gap-4">
    <h2 class="flex items-center gap-2 text-lg font-semibold">
      <FileUp class="size-5 text-primary" aria-hidden="true" />JSON importieren
    </h2>
    <label class="grid min-w-0 gap-1 text-sm"
      >Zielunternehmen
      <Select v-model="company" :disabled="locked">
        <option value="">
          {{ access.scope === 'staff' ? 'Ohne Unternehmen (nur freie Kurse)' : 'Unternehmen wählen' }}
        </option>
        <option v-for="c in access.companies" :key="c.id" :value="c.id">
          {{ c.name }}
        </option>
      </Select>
    </label>
    <FilePicker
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
    <p v-if="busy" role="status" class="flex items-center gap-2 text-sm">
      <LoaderCircle aria-hidden="true" class="size-4 motion-safe:animate-spin" />{{
        busy === 'read'
          ? 'Dateien werden geprüft …'
          : busy === 'check'
            ? 'Vorhandene Kurse werden abgeglichen …'
            : 'Import läuft …'
      }}
    </p>
    <TransferDiagnostic v-if="issue" :issue="issue" />
    <div v-if="entryCount" class="grid gap-3 border-t pt-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-sm font-medium" role="status"
          >{{ entryCount }} {{ entryCount === 1 ? 'Eintrag' : 'Einträge' }} · {{ complete }} importiert ·
          {{ commitCount }} ausgewählt</span
        >
        <div class="flex flex-wrap items-center gap-2">
          <Button v-if="!locked" variant="outline" size="sm" @click="$emit('check')"
            ><RefreshCw aria-hidden="true" />Erneut abgleichen</Button
          >
          <Button v-if="busy === 'read' || busy === 'check'" variant="outline" @click="$emit('reset')"
            >Abbrechen</Button
          >
        </div>
      </div>
      <progress
        v-if="complete + commitCount > 0"
        :value="complete"
        :max="complete + commitCount"
        aria-label="Importfortschritt"
        class="h-2 w-full appearance-none overflow-hidden rounded-full bg-secondary accent-primary [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-primary [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-secondary [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-primary"
      />
    </div>
  </Card>
</template>
