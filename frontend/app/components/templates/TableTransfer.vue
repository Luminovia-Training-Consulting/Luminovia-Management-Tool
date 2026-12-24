<script setup lang="ts" generic="T extends TablePayload">
import type { TableColumn } from '@nuxt/ui'
import { computed, defineComponent, h, ref, shallowRef } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import type { RequestContext } from '~/lib/scoped-rpc'
import {
  downloadTable,
  tableError,
  type TableFormat,
  type TablePayload,
  type TableRow,
} from '~/lib/table-transfer'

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

const BodyHost = defineComponent({
  props: { inDialog: Boolean, label: { type: String, required: true } },
  setup(hostProps, { slots }) {
    return () =>
      hostProps.inDialog
        ? h('div', { class: 'grid min-w-0 gap-3 text-sm' }, slots.default?.())
        : h(
            PortalDisclosure,
            { class: 'text-sm', triggerClass: 'font-medium' },
            {
              summary: () => hostProps.label,
              default: () => h('div', { class: 'mt-4 grid min-w-0 gap-3' }, slots.default?.()),
            },
          )
  },
})

const preview = shallowRef<TableRow<T>[]>([])
const previewSearch = ref('')
const selectedKeys = shallowRef<string[]>([])
const confirmedKeys = shallowRef<ReadonlySet<string>>(new Set())
const skippedKeys = shallowRef<ReadonlySet<string>>(new Set())
const skipInvalidOnBatch = ref(false)
const errorKey = ref('')
const busy = ref(false),
  notice = ref(''),
  noticeTone = ref<'success' | 'destructive'>('success')

const confirmedCount = computed(() => confirmedKeys.value.size)
const skippedCount = computed(() => skippedKeys.value.size)
const selectedSet = computed(() => new Set(selectedKeys.value))

const duplicateKeys = computed(() => {
  const counts = new Map<string, number>()
  const sigByKey = new Map<string, string>()
  for (const row of preview.value) {
    const sig = JSON.stringify(row.columns)
    sigByKey.set(row.key, sig)
    counts.set(sig, (counts.get(sig) ?? 0) + 1)
  }
  const dupes = new Set<string>()
  for (const [key, sig] of sigByKey) {
    if ((counts.get(sig) ?? 0) > 1) dupes.add(key)
  }
  return dupes
})

const filteredPreview = computed(() => {
  const term = previewSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return preview.value
  return preview.value.filter(
    (row) =>
      String(row.rowNumber).includes(term) ||
      row.columns.some((col) => col.toLocaleLowerCase('de').includes(term)),
  )
})

const pendingRows = computed(() =>
  preview.value.filter(
    (row) =>
      !confirmedKeys.value.has(row.key) && !skippedKeys.value.has(row.key) && selectedSet.value.has(row.key),
  ),
)

const exportableOpenRows = computed(() =>
  pendingRows.value.length
    ? pendingRows.value
    : preview.value.filter((row) => !confirmedKeys.value.has(row.key) && !skippedKeys.value.has(row.key)),
)

const selectableFilteredRows = computed(() =>
  filteredPreview.value.filter((row) => !confirmedKeys.value.has(row.key) && !skippedKeys.value.has(row.key)),
)

function resetPreviewState() {
  preview.value = []
  previewSearch.value = ''
  selectedKeys.value = []
  confirmedKeys.value = new Set()
  skippedKeys.value = new Set()
  errorKey.value = ''
}

function toggleRowSelect(key: string, checked: boolean) {
  if (confirmedKeys.value.has(key) || skippedKeys.value.has(key)) return
  if (checked) {
    if (!selectedKeys.value.includes(key)) selectedKeys.value = [...selectedKeys.value, key]
  } else {
    selectedKeys.value = selectedKeys.value.filter((item) => item !== key)
  }
}

function selectAllFiltered() {
  const next = new Set(selectedKeys.value)
  for (const row of selectableFilteredRows.value) next.add(row.key)
  selectedKeys.value = [...next]
}

function clearSelection() {
  selectedKeys.value = []
}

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
    resetPreviewState()
    const loaded = await props.read(file)
    preview.value = loaded
    selectedKeys.value = loaded.map((row) => row.key)
  })
}

function apply() {
  void run(async () => {
    const startConfirmed = confirmedKeys.value.size
    errorKey.value = ''
    const queue = [...pendingRows.value]
    try {
      for (const row of queue) {
        try {
          await props.save(row)
          const next = new Set(confirmedKeys.value)
          next.add(row.key)
          confirmedKeys.value = next
        } catch (error) {
          if (skipInvalidOnBatch.value) {
            const nextSkipped = new Set(skippedKeys.value)
            nextSkipped.add(row.key)
            skippedKeys.value = nextSkipped
            selectedKeys.value = selectedKeys.value.filter((item) => item !== row.key)
            continue
          }
          errorKey.value = row.key
          throw error
        }
      }
      const totalConfirmed = confirmedKeys.value.size
      const totalSkipped = skippedKeys.value.size
      noticeTone.value = 'success'
      notice.value = totalSkipped
        ? `${totalConfirmed} Einträge übernommen, ${totalSkipped} übersprungen.`
        : `${totalConfirmed} Einträge übernommen.`
      resetPreviewState()
    } catch (error) {
      const failedRow = preview.value.find((row) => row.key === errorKey.value)
      noticeTone.value = 'destructive'
      notice.value = 'Zeile ' + (failedRow?.rowNumber ?? '?') + ' · ' + tableError(error)
    } finally {
      if (confirmedKeys.value.size > startConfirmed) emit('changed')
    }
  })
}

function skipErrorRow() {
  if (!errorKey.value || busy.value) return
  const next = new Set(skippedKeys.value)
  next.add(errorKey.value)
  skippedKeys.value = next
  selectedKeys.value = selectedKeys.value.filter((item) => item !== errorKey.value)
  errorKey.value = ''
  notice.value = ''
}

function download(format: TableFormat, pending = false) {
  void run(() =>
    downloadTable(
      props.ctx,
      props.name + (pending ? '-pending' : '-template'),
      props.headers,
      format,
      pending ? exportableOpenRows.value.map((r) => r.columns) : [],
    ),
  )
}

const previewColumns = computed<TableColumn<TableRow<T>>[]>(() => [
  {
    id: 'select',
    header: 'Ausw.',
    meta: { class: { th: 'w-10 px-3 py-2', td: 'px-3 py-2' } },
  },
  {
    accessorKey: 'rowNumber',
    header: 'Zeile',
    meta: { class: { th: 'px-3 py-2', td: 'px-3 py-2 font-mono tabular-nums text-foreground' } },
  },
  {
    id: 'status',
    header: 'Status',
    meta: { class: { th: 'px-3 py-2', td: 'px-3 py-2 whitespace-nowrap' } },
  },
  ...props.headers.map((header, i): TableColumn<TableRow<T>> => ({
    id: `col-${i}`,
    header,
    cell: ({ row }) => row.original.columns[i] || '–',
    meta: {
      class: {
        th: 'px-3 py-2 whitespace-nowrap',
        td: 'max-w-52 px-3 py-2 whitespace-pre-wrap wrap-anywhere text-foreground',
      },
    },
  })),
])

const tableUi = {
  root: 'max-h-72 w-full min-w-0 overflow-auto rounded-2xl border border-hairline bg-card shadow-2xs',
  base: 'w-full border-collapse text-left text-sm',
  thead: 'bg-surface-muted/60',
  tbody:
    'divide-y divide-hairline/70 [&>tr]:align-top [&>tr]:text-xs [&>tr]:transition-colors [&>tr:hover]:bg-surface-muted/40',
  th: 'px-3 py-2 font-display text-xs font-semibold tracking-wider text-muted-foreground uppercase',
  td: 'px-3 py-2 text-xs text-foreground',
}
</script>
<template>
  <BodyHost :in-dialog="Boolean(inDialog)" :label="label">
    <slot :busy="busy" :run="run" />
    <div class="flex flex-wrap gap-2">
      <UButton
        v-for="format in ['csv', 'xlsx'] as const"
        :key="format"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="download(format)"
        >{{ format.toUpperCase() }}-Vorlage</UButton
      >
    </div>
    <PortalFilePicker
      label="JSON, CSV oder XLSX zur Prüfung auswählen"
      accept=".json,.csv,.xlsx"
      :disabled="busy"
      @select="select"
    />
    <template v-if="preview.length">
      <p role="status" class="tabular-nums">
        {{ confirmedCount }} von {{ preview.length }} bestätigt<template v-if="skippedCount">
          · {{ skippedCount }} übersprungen</template
        ><template v-if="duplicateKeys.size"> · {{ duplicateKeys.size }} mögliche Duplikate</template> ·
        {{ pendingRows.length }} ausgewählt. Jede Zeile wird einzeln gespeichert.
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <SearchField
          v-model="previewSearch"
          class="w-full sm:min-w-48 sm:flex-1"
          label="Vorschau durchsuchen"
          placeholder="Zeilennummer oder Zellwert suchen"
          :disabled="busy"
        />
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || !selectableFilteredRows.length"
          @click="selectAllFiltered"
        >
          Alle auswählen
        </UButton>
        <UButton
          v-if="selectedKeys.length"
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy"
          @click="clearSelection"
        >
          Auswahl aufheben
        </UButton>
      </div>
      <UCheckbox v-model="skipInvalidOnBatch" label="Fehlerhafte Zeilen überspringen" :disabled="busy" />
      <UTable
        :data="filteredPreview"
        :columns="previewColumns"
        caption="Importvorschau"
        :get-row-id="(row) => row.key"
        :ui="tableUi"
      >
        <template #select-cell="{ row }">
          <UCheckbox
            :model-value="selectedSet.has(row.original.key)"
            :disabled="busy || confirmedKeys.has(row.original.key) || skippedKeys.has(row.original.key)"
            :aria-label="'Zeile ' + row.original.rowNumber + ' auswählen'"
            @update:model-value="toggleRowSelect(row.original.key, $event === true)"
          />
        </template>
        <template #rowNumber-cell="{ row }">
          {{ row.original.rowNumber }}
        </template>
        <template #status-cell="{ row }">
          <div class="flex flex-wrap items-center gap-1">
            <UBadge v-if="confirmedKeys.has(row.original.key)" color="success" variant="subtle">
              Bestätigt
            </UBadge>
            <UBadge v-else-if="skippedKeys.has(row.original.key)" color="neutral" variant="soft">
              Übersprungen
            </UBadge>
            <UBadge v-else-if="errorKey === row.original.key" color="error" variant="subtle">Fehler</UBadge>
            <UBadge v-else color="neutral" variant="outline">Offen</UBadge>
            <UBadge v-if="duplicateKeys.has(row.original.key)" color="warning" variant="subtle">
              Duplikat
            </UBadge>
          </div>
        </template>
        <template #empty>Keine Zeilen für diese Suche gefunden.</template>
      </UTable>
      <div class="flex flex-wrap gap-2">
        <UButton
          v-for="format in ['json', 'xlsx', 'csv'] as const"
          :key="format"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || !exportableOpenRows.length"
          @click="download(format, true)"
          >Offene Zeilen als {{ format.toUpperCase() }}</UButton
        >
        <UButton
          v-if="errorKey"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="skipErrorRow"
        >
          Zeile überspringen
        </UButton>
        <UButton class="rounded-full" :disabled="busy || !pendingRows.length" @click="apply">{{
          confirmedCount || skippedCount ? 'Fortsetzen' : 'Import bestätigen'
        }}</UButton>
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="resetPreviewState"
          >Vorschau schließen</UButton
        >
      </div>
    </template>
    <UAlert
      v-if="notice"
      :color="noticeTone === 'destructive' ? 'error' : 'success'"
      variant="subtle"
      :role="noticeTone === 'destructive' ? 'alert' : 'status'"
      :description="notice"
    />
  </BodyHost>
</template>
