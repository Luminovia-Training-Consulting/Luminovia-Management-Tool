<script setup lang="ts">
import { addMonths, endOfMonth, format, startOfMonth } from 'date-fns'
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { parseCivilDate, validZone } from '../../../shared/courses/instants'
import { getDateTimeFormatter } from '~/lib/format-cache'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { exportCalendar, importCalendar, parseImport, type CalendarPreview } from '~/lib/agenda-tools'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { courseTime } from '~/lib/course-library'
const props = defineProps<{ day: string; zone: string }>()
const emit = defineEmits<{ changed: [] }>()
const client = usePortal()
const { session } = usePortalAuth()
const initial = parseCivilDate(props.day)
const first = initial ? new Date(initial.year, initial.month - 1, 1, 12) : startOfMonth(new Date())
const from = ref(format(first, 'yyyy-MM-dd'))
const to = ref(format(endOfMonth(first), 'yyyy-MM-dd'))
const personal = ref(false)
const preview = shallowRef<CalendarPreview>()
const previewSearch = ref('')
const selectedUids = shallowRef<ReadonlySet<string>>(new Set())
const lastUid = ref('')
let nextShiftKey = false
const busy = ref(false)
const message = ref(''),
  error = ref('')
let controller: AbortController | undefined

const rangeInvalidMessage = computed(() => {
  if (!from.value || !to.value) return 'Bitte Start- und Enddatum auswählen.'
  if (to.value < from.value) return 'Das Enddatum muss nach oder am Startdatum liegen.'
  if (from.value.slice(0, 7) !== to.value.slice(0, 7)) {
    return 'Bitte Start- und Enddatum innerhalb desselben Kalendermonats wählen.'
  }
  return ''
})

function setMonthPreset(offsetMonths: number) {
  const safeZone = validZone(props.zone) ? props.zone : 'UTC'
  const parts = getDateTimeFormatter('en-US', {
    timeZone: safeZone,
    year: 'numeric',
    month: '2-digit',
  }).formatToParts(Date.now())
  let year = 0
  let month = 0
  for (const part of parts) {
    if (part.type === 'year') year = Number(part.value)
    else if (part.type === 'month') month = Number(part.value)
  }
  const target = addMonths(new Date(year, month - 1, 1, 12), offsetMonths)
  from.value = format(target, 'yyyy-MM-dd')
  to.value = format(endOfMonth(target), 'yyyy-MM-dd')
  error.value = ''
}

const overlappingUids = computed(() => {
  const events = preview.value?.p_events ?? []
  const flagged = new Set<string>()
  const intervals = events
    .map((row) => ({ uid: row.uid, start: Date.parse(row.starts_at), end: Date.parse(row.ends_at) }))
    .filter((item) => Number.isFinite(item.start) && Number.isFinite(item.end))
    .sort((a, b) => a.start - b.start)
  for (let i = 0; i < intervals.length; i++) {
    const cur = intervals[i]!
    for (let j = i + 1; j < intervals.length; j++) {
      const nxt = intervals[j]!
      if (nxt.start >= cur.end) break
      flagged.add(cur.uid)
      flagged.add(nxt.uid)
    }
  }
  return flagged
})

const filteredPreviewEvents = computed(() => {
  const events = preview.value?.p_events ?? []
  const term = previewSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return events
  return events.filter(
    (row) =>
      row.title.toLocaleLowerCase('de').includes(term) ||
      (row.description ?? '').toLocaleLowerCase('de').includes(term),
  )
})

const selectedEvents = computed(() =>
  preview.value ? preview.value.p_events.filter((row) => selectedUids.value.has(row.uid)) : [],
)
const allSelected = computed(
  () =>
    Boolean(filteredPreviewEvents.value.length) &&
    filteredPreviewEvents.value.every((row) => selectedUids.value.has(row.uid)),
)
function reset() {
  controller?.abort()
  preview.value = undefined
  previewSearch.value = ''
  selectedUids.value = new Set()
  lastUid.value = ''
  message.value = error.value = ''
  busy.value = false
}
function toggleUid(uid: string, checked: boolean) {
  const useShift = nextShiftKey
  nextShiftKey = false
  const next = new Set(selectedUids.value)
  if (useShift && lastUid.value && lastUid.value !== uid) {
    const ordered = filteredPreviewEvents.value.map((row) => row.uid)
    const startIdx = ordered.indexOf(lastUid.value)
    const endIdx = ordered.indexOf(uid)
    if (startIdx >= 0 && endIdx >= 0) {
      const [start, end] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
      for (let i = start; i <= end; i++) {
        const rangeUid = ordered[i]
        if (!rangeUid) continue
        if (checked) next.add(rangeUid)
        else next.delete(rangeUid)
      }
      selectedUids.value = next
      lastUid.value = uid
      return
    }
  }
  if (checked) next.add(uid)
  else next.delete(uid)
  selectedUids.value = next
  lastUid.value = uid
}
function toggleAllUids(checked: boolean) {
  if (!filteredPreviewEvents.value.length) return
  const next = new Set(selectedUids.value)
  for (const row of filteredPreviewEvents.value) {
    if (checked) next.add(row.uid)
    else next.delete(row.uid)
  }
  selectedUids.value = next
}
function exportPreviewCsv() {
  const list = filteredPreviewEvents.value
  if (!list.length) return
  downloadCsv(
    'luminovia-kalender-vorschau.csv',
    ['Titel', 'Beginn', 'Ende', 'Zeitzone', 'Überschneidung', 'Beschreibung'],
    list.map((row) => [
      row.title,
      courseTime(row.starts_at, row.time_zone),
      courseTime(row.ends_at, row.time_zone),
      row.time_zone,
      overlappingUids.value.has(row.uid) ? 'Ja' : 'Nein',
      row.description ?? '',
    ]),
  )
}
function describeTransferError(cause: unknown, action: 'export' | 'read' | 'import'): string {
  const raw = cause instanceof Error ? cause.message : ''
  if (raw.includes('limit') || raw.includes('500')) {
    return 'Maximal 500 Termine pro Vorgang möglich. Bitte Zeitraum eingrenzen.'
  }
  if (raw.includes('format') || raw.includes('invalid_file') || raw.includes('parse')) {
    return 'Ungültiges Dateiformat. Bitte eine gültige ICS- oder JSON-Kalenderdatei wählen.'
  }
  if (raw.includes('range') || raw.includes('month') || raw.includes('date')) {
    return 'Der gewählte Zeitraum liegt außerhalb eines einzelnen Kalendermonats.'
  }
  if (action === 'read') {
    return 'Datei konnte nicht gelesen werden. Bitte Dateiformat und Zeitraum (max. 500 Termine) prüfen.'
  }
  if (action === 'export') {
    return 'Export fehlgeschlagen. Bitte einen gültigen Zeitraum innerhalb eines Monats wählen.'
  }
  return 'Import nicht bestätigt. Bitte Kalender vor einem erneuten Versuch prüfen.'
}
onScopeDispose(reset)
watch(() => session.value?.user.id, reset, { flush: 'sync' })
async function run(action: 'export' | 'read' | 'import', file?: File) {
  if (!client || !session.value || busy.value) return
  if (action !== 'import' && rangeInvalidMessage.value) {
    error.value = rangeInvalidMessage.value
    return
  }
  controller = new AbortController()
  const ctx = { client, session: session.value, signal: controller.signal }
  busy.value = true
  message.value = error.value = ''
  try {
    if (action === 'export') {
      const ics = await exportCalendar(ctx, from.value, to.value, props.zone, personal.value)
      if (!ctx.signal.aborted)
        saveBlob(
          new Blob([ics], { type: 'text/calendar;charset=utf-8' }),
          'kalender-' + from.value + '_' + to.value + '.ics',
        )
    } else if (action === 'read' && file) {
      preview.value = undefined
      previewSearch.value = ''
      selectedUids.value = new Set()
      lastUid.value = ''
      const rows = await parseImport(file, props.zone, from.value, to.value, ctx.signal)
      if (!ctx.signal.aborted) {
        preview.value = rows
        selectedUids.value = new Set(rows.p_events.map((row) => row.uid))
      }
    } else if (action === 'import' && preview.value && selectedEvents.value.length) {
      const result = await importCalendar(ctx, { p_events: selectedEvents.value })
      if (ctx.signal.aborted) return
      message.value = result.created + ' angelegt · ' + result.skipped + ' übersprungen'
      preview.value = undefined
      previewSearch.value = ''
      selectedUids.value = new Set()
      lastUid.value = ''
      emit('changed')
    }
  } catch (cause) {
    if (!ctx.signal.aborted) error.value = describeTransferError(cause, action)
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <fieldset :disabled="busy" class="grid min-w-0 gap-3 text-sm">
    <p>Zeitzone · {{ zone }}</p>
    <div class="flex flex-wrap gap-2">
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        @click="setMonthPreset(0)"
      >
        Aktueller Monat
      </UButton>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        @click="setMonthPreset(1)"
      >
        Nächster Monat
      </UButton>
    </div>
    <label class="grid gap-1">Von<UInput v-model="from" type="date" required class="w-full" /></label>
    <label class="grid gap-1"
      >Bis einschließlich<UInput v-model="to" type="date" required class="w-full"
    /></label>
    <UAlert
      v-if="rangeInvalidMessage"
      color="warning"
      variant="subtle"
      role="status"
      :description="rangeInvalidMessage"
    />
    <h3 class="border-t pt-3 font-semibold">Kalender exportieren</h3>
    <p>Der Export umfasst bis zu 500 Termine innerhalb eines Monats.</p>
    <UCheckbox v-model="personal" label="Private Termine einschließen" />
    <ExportButton format="ics" :disabled="!!rangeInvalidMessage" @click="run('export')">
      ICS herunterladen
    </ExportButton>
    <h3 class="border-t pt-3 font-semibold">Private Termine importieren</h3>
    <PortalFilePicker
      label="ICS oder JSON auswählen"
      accept=".ics,.json"
      :disabled="!!rangeInvalidMessage"
      @select="run('read', $event)"
    />
    <UAlert v-if="busy" color="info" variant="subtle" role="status" description="Verarbeitung läuft …" />
    <UAlert v-if="message" color="success" variant="subtle" role="status" :description="message" />
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <template v-if="preview">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <p class="tabular-nums">
            Vorschau · {{ selectedEvents.length }} von {{ preview.p_events.length }}
            {{ preview.p_events.length === 1 ? 'Termin' : 'Termine' }} ausgewählt
          </p>
          <UBadge v-if="overlappingUids.size" color="warning" variant="subtle" class="tabular-nums">
            {{ overlappingUids.size }} Überschneidungen
          </UBadge>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportPreviewCsv"
          >
            Vorschau CSV
          </UButton>
          <UCheckbox
            :model-value="allSelected"
            label="Alle auswählen"
            @update:model-value="toggleAllUids($event === true)"
          />
        </div>
      </div>
      <SearchField
        v-if="preview.p_events.length > 0"
        v-model="previewSearch"
        label="Vorschau durchsuchen"
        placeholder="Titel oder Beschreibung suchen"
      />
      <ul class="max-h-60 divide-y overflow-y-auto">
        <li
          v-for="row in filteredPreviewEvents"
          :key="row.uid"
          class="flex items-start gap-2.5 py-2 wrap-anywhere"
        >
          <span class="mt-0.5 shrink-0" @pointerdown="nextShiftKey = $event.shiftKey">
            <UCheckbox
              :model-value="selectedUids.has(row.uid)"
              :aria-label="row.title + ' importieren'"
              class="min-h-6 gap-0"
              @update:model-value="toggleUid(row.uid, $event === true)"
            />
          </span>
          <div class="grid min-w-0 flex-1 gap-0.5">
            <div class="flex flex-wrap items-center gap-2">
              <strong>{{ row.title }}</strong>
              <UBadge v-if="overlappingUids.has(row.uid)" color="warning" variant="subtle"
                >Überschneidung</UBadge
              >
            </div>
            <span class="tabular-nums">
              {{ courseTime(row.starts_at, row.time_zone) }} – {{ courseTime(row.ends_at, row.time_zone) }} ·
              {{ row.time_zone }}
            </span>
            <p v-if="row.description">{{ row.description }}</p>
          </div>
        </li>
      </ul>
      <UButton color="primary" variant="solid" :disabled="!selectedEvents.length" @click="run('import')">
        Ausgewählte Termine importieren ({{ selectedEvents.length }})
      </UButton>
      <UButton color="neutral" variant="outline" @click="reset">Abbrechen</UButton>
    </template>
  </fieldset>
</template>
