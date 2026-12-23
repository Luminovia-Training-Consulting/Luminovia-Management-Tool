<script setup lang="ts">
import { FileUp, LoaderCircle, RefreshCw } from 'lucide-vue-next'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import type { Access } from '~/lib/exchange-review'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Alert from '~/components/ui/Alert.vue'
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
  applyCompanyAll: []
}>()
</script>

<template>
  <Card accent="peach" class="grid min-w-0 gap-4 rounded-2xl">
    <h3 class="flex items-center gap-2 font-display text-lg font-semibold tracking-tight">
      <FileUp class="size-5 text-tone" aria-hidden="true" />JSON importieren
    </h3>
    <div class="grid min-w-0 gap-2">
      <FieldLabel label="Zielunternehmen">
        <Select v-model="company" :disabled="locked">
          <option value="">
            {{ access.scope === 'staff' ? 'Ohne Unternehmen (nur freie Kurse)' : 'Unternehmen wählen' }}
          </option>
          <option v-for="c in access.companies" :key="c.id" :value="c.id">
            {{ c.name }}
          </option>
        </Select>
      </FieldLabel>
      <div v-if="entryCount && !locked && (access.scope === 'staff' || company)" class="flex flex-wrap gap-2">
        <Button variant="outline" size="sm" shape="pill" @click="$emit('applyCompanyAll')">
          Unternehmen für alle übernehmen
        </Button>
      </div>
    </div>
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
    <Alert v-if="busy" tone="info" role="status" class="flex items-center gap-2">
      <LoaderCircle aria-hidden="true" class="size-4 shrink-0 motion-safe:animate-spin" />
      <span>{{
        busy === 'read'
          ? 'Dateien werden geprüft …'
          : busy === 'check'
            ? 'Vorhandene Kurse werden abgeglichen …'
            : 'Import läuft …'
      }}</span>
    </Alert>
    <TransferDiagnostic v-if="issue" :issue="issue" />
    <div v-if="entryCount" class="grid gap-3 border-t border-hairline/80 pt-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-sm font-medium tabular-nums" role="status"
          >{{ entryCount }} {{ entryCount === 1 ? 'Eintrag' : 'Einträge' }} · {{ complete }} importiert ·
          {{ commitCount }} ausgewählt</span
        >
        <div class="flex flex-wrap items-center gap-2">
          <Button v-if="!locked" variant="tinted" size="sm" shape="pill" @click="$emit('check')"
            ><RefreshCw aria-hidden="true" />Erneut abgleichen</Button
          >
          <Button
            v-if="busy === 'read' || busy === 'check'"
            variant="outline"
            size="sm"
            shape="pill"
            @click="$emit('reset')"
            >Abbrechen</Button
          >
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
  </Card>
</template>
