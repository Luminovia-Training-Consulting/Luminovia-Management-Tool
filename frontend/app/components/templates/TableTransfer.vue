<script setup lang="ts" generic="T extends TablePayload">
import Alert from '~/components/ui/Alert.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import { shallowRef, ref } from 'vue'
import {
  downloadTable,
  tableError,
  type TableFormat,
  type TablePayload,
  type TableRow,
} from '~/lib/table-transfer'
import type { RequestContext } from '~/lib/scoped-rpc'
import FilePicker from '~/components/ui/FilePicker.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{
  ctx: RequestContext
  label: string
  name: string
  headers: readonly string[]
  read: (file: File) => Promise<TableRow<T>[]>
  save: (row: TableRow<T>) => Promise<void>
  inDialog?: boolean
}>()
const emit = defineEmits<{ changed: [] }>()
const preview = shallowRef<TableRow<T>[]>([])
const busy = ref(false),
  notice = ref(''),
  noticeTone = ref<'success' | 'destructive'>('success'),
  confirmed = ref(0)
async function run(action: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  notice.value = ''
  try {
    await action()
  } catch (error) {
    noticeTone.value = 'destructive'
    notice.value = tableError(error)
  } finally {
    busy.value = false
  }
}
function select(file: File) {
  void run(async () => {
    preview.value = []
    confirmed.value = 0
    preview.value = await props.read(file)
  })
}
function apply() {
  void run(async () => {
    const start = confirmed.value
    try {
      while (confirmed.value < preview.value.length) {
        const row = preview.value[confirmed.value]!
        await props.save(row)
        confirmed.value++
      }
      noticeTone.value = 'success'
      notice.value = confirmed.value + ' Einträge übernommen.'
      preview.value = []
    } catch (error) {
      noticeTone.value = 'destructive'
      notice.value = 'Zeile ' + preview.value[confirmed.value]?.rowNumber + ' · ' + tableError(error)
    } finally {
      if (confirmed.value > start) emit('changed')
    }
  })
}
function download(format: TableFormat, pending = false) {
  void run(() =>
    downloadTable(
      props.ctx,
      props.name + (pending ? '-pending' : '-template'),
      props.headers,
      format,
      pending ? preview.value.slice(confirmed.value).map((r) => r.columns) : [],
    ),
  )
}
</script>
<template>
  <div v-if="inDialog" class="grid min-w-0 gap-3 text-sm">
    <slot :busy="busy" :run="run" />
    <div class="flex flex-wrap gap-2">
      <Button
        v-for="format in ['csv', 'xlsx'] as const"
        :key="format"
        variant="outline"
        shape="pill"
        :disabled="busy"
        @click="download(format)"
        >{{ format.toUpperCase() }}-Vorlage</Button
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
          {{ row.columns[0] }} {{ index < confirmed ? '✓' : '' }}
          <Disclosure label="Details prüfen">
            <dl>
              <template v-for="(column, i) in headers" :key="column"
                ><dt class="font-medium">{{ column }}</dt>
                <dd class="whitespace-pre-wrap">{{ row.columns[i] || '–' }}</dd></template
              >
            </dl>
          </Disclosure>
        </li>
      </ol>
      <div class="flex flex-wrap gap-2">
        <Button
          v-for="format in ['json', 'xlsx'] as const"
          :key="format"
          variant="outline"
          shape="pill"
          :disabled="busy"
          @click="download(format, true)"
          >Offene Zeilen als {{ format.toUpperCase() }}</Button
        >
        <Button shape="pill" :disabled="busy" @click="apply">{{
          confirmed ? 'Fortsetzen' : 'Import bestätigen'
        }}</Button>
        <Button :disabled="busy" variant="outline" shape="pill" @click="preview = []"
          >Vorschau schließen</Button
        >
      </div>
    </template>
    <Alert v-if="notice" :tone="noticeTone">{{ notice }}</Alert>
  </div>
  <Disclosure v-else class="text-sm" trigger-class="font-medium">
    <template #summary>{{ label }}</template>
    <div class="mt-4 grid min-w-0 gap-3">
      <slot :busy="busy" :run="run" />
      <div class="flex flex-wrap gap-2">
        <Button
          v-for="format in ['csv', 'xlsx'] as const"
          :key="format"
          variant="outline"
          :disabled="busy"
          @click="download(format)"
          >{{ format.toUpperCase() }}-Vorlage</Button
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
            {{ row.columns[0] }} {{ index < confirmed ? '✓' : '' }}
            <Disclosure label="Details prüfen">
              <dl>
                <template v-for="(column, i) in headers" :key="column"
                  ><dt class="font-medium">{{ column }}</dt>
                  <dd class="whitespace-pre-wrap">{{ row.columns[i] || '–' }}</dd></template
                >
              </dl>
            </Disclosure>
          </li>
        </ol>
        <div class="flex flex-wrap gap-2">
          <Button
            v-for="format in ['json', 'xlsx'] as const"
            :key="format"
            variant="outline"
            :disabled="busy"
            @click="download(format, true)"
            >Offene Zeilen als {{ format.toUpperCase() }}</Button
          >
          <Button :disabled="busy" @click="apply">{{
            confirmed ? 'Fortsetzen' : 'Import bestätigen'
          }}</Button>
          <Button :disabled="busy" variant="outline" @click="preview = []">Vorschau schließen</Button>
        </div></template
      >
      <Alert v-if="notice" :tone="noticeTone">{{ notice }}</Alert>
    </div>
  </Disclosure>
</template>
