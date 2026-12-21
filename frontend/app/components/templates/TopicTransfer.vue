<script setup lang="ts">
import { ref, computed } from 'vue'
import type { AdminContext } from '~/lib/admin'
import {
  topicPreview,
  topicTemplate,
  topicError,
  exportTopics,
  batchSize,
  importTopic,
  type TaxonomyTopic,
  type TopicRow,
} from '~/lib/topics'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
const props = defineProps<{ ctx: AdminContext; items: TaxonomyTopic[] }>()
const emit = defineEmits<{ changed: [] }>()
const active = computed(() => props.items.filter((t) => !t.archived_at))
const preview = ref<TopicRow[]>([]),
  busy = ref(false),
  notice = ref(''),
  confirmed = ref(0)
async function run(action: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  notice.value = ''
  try {
    await action()
  } catch (error) {
    notice.value = topicError(error)
  } finally {
    busy.value = false
  }
}
function select(file: File) {
  void run(async () => {
    preview.value = []
    confirmed.value = 0
    preview.value = await topicPreview(file)
  })
}
function apply() {
  void run(async () => {
    try {
      while (confirmed.value < preview.value.length) {
        const row = preview.value[confirmed.value]!
        await importTopic(props.ctx, row)
        confirmed.value++
      }
      notice.value = confirmed.value + ' Einträge übernommen.'
      preview.value = []
    } finally {
      if (confirmed.value) emit('changed')
    }
  })
}
</script>
<template>
  <details class="rounded-lg border p-4 text-sm">
    <summary class="cursor-pointer font-medium">JSON-Import und Export</summary>
    <div class="mt-4 grid gap-3">
      <p>
        Aktive Suchtreffer in Gruppen bis {{ batchSize }} Einträge. Enthalten sind beide Namen, Typ, Aliasse
        und Beschreibungen. Hierarchie und Kursverweise bleiben im Portal.
      </p>
      <div class="flex flex-wrap gap-2">
        <Button
          v-for="format in ['csv', 'xlsx'] as const"
          :key="format"
          variant="outline"
          :disabled="busy"
          @click="run(() => topicTemplate(ctx, format))"
          >{{ format.toUpperCase() }}-Vorlage</Button
        >
        <Button
          v-for="page in Math.ceil(active.length / batchSize)"
          :key="page"
          variant="outline"
          :disabled="busy"
          @click="run(() => exportTopics(ctx, active, (page - 1) * batchSize))"
          >JSON {{ (page - 1) * batchSize + 1 }}–{{ Math.min(active.length, page * batchSize) }}</Button
        >
      </div>
      <FilePicker
        label="JSON, CSV oder XLSX zur Prüfung auswählen"
        accept=".json,.csv,.xlsx"
        :disabled="busy"
        @select="select"
      />
      <template v-if="preview.length">
        <p role="status">
          {{ confirmed }} von {{ preview.length }} bestätigt. Jede Zeile wird einzeln gespeichert.
        </p>
        <ol class="max-h-52 list-inside list-decimal overflow-auto">
          <li v-for="(row, index) in preview" :key="row.key" class="wrap-anywhere">
            {{ row.payload.label_de }} · {{ row.payload.label_en }} · {{ row.payload.kind }}
            {{ index < confirmed ? '✓' : '' }}
            <details
              v-if="row.payload.aliases.length || row.payload.description_de || row.payload.description_en"
            >
              <summary class="cursor-pointer">Details prüfen</summary>
              <p>{{ row.payload.aliases.join(', ') }}</p>
              <p>{{ row.payload.description_de }}</p>
              <p>{{ row.payload.description_en }}</p>
            </details>
          </li>
        </ol>
        <div class="flex flex-wrap gap-2">
          <Button
            v-for="format in ['json', 'xlsx'] as const"
            :key="format"
            variant="outline"
            :disabled="busy"
            @click="run(() => topicTemplate(ctx, format, preview.slice(confirmed)))"
            >Offene Zeilen als {{ format.toUpperCase() }}</Button
          >
          <Button :disabled="busy" @click="apply">{{
            confirmed ? 'Fortsetzen' : 'Import bestätigen'
          }}</Button><Button :disabled="busy" variant="outline" @click="preview = []"
            >Vorschau schließen</Button
          >
        </div>
      </template>
      <p v-if="notice" role="status">{{ notice }}</p>
    </div>
  </details>
</template>
