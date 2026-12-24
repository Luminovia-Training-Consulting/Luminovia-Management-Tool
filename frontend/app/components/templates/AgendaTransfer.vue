<script setup lang="ts">
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { DateTime } from 'luxon'
import ExportButton from '~/components/atoms/ExportButton.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { exportCalendar, importCalendar, parseImport, type CalendarPreview } from '~/lib/agenda-tools'
import { saveBlob } from '~/lib/document-download'
import { courseTime } from '~/lib/course-library'
const props = defineProps<{ day: string; zone: string }>()
const emit = defineEmits<{ changed: [] }>()
const client = usePortal()
const { session } = usePortalAuth()
const first = DateTime.fromISO(props.day, { zone: 'UTC' }).startOf('month')
const from = ref(first.toISODate()!)
const to = ref(first.endOf('month').toISODate()!)
const personal = ref(false)
const preview = shallowRef<CalendarPreview>()
const selectedUids = shallowRef<ReadonlySet<string>>(new Set())
const busy = ref(false)
const message = ref(''),
  error = ref('')
let controller: AbortController | undefined
const selectedEvents = computed(() =>
  preview.value ? preview.value.p_events.filter((row) => selectedUids.value.has(row.uid)) : [],
)
const allSelected = computed(
  () =>
    Boolean(preview.value?.p_events.length) && selectedEvents.value.length === preview.value!.p_events.length,
)
function reset() {
  controller?.abort()
  preview.value = undefined
  selectedUids.value = new Set()
  message.value = error.value = ''
  busy.value = false
}
function toggleUid(uid: string) {
  const next = new Set(selectedUids.value)
  if (next.has(uid)) next.delete(uid)
  else next.add(uid)
  selectedUids.value = next
}
function toggleAllUids(checked: boolean) {
  if (!preview.value) return
  selectedUids.value = checked ? new Set(preview.value.p_events.map((row) => row.uid)) : new Set()
}
onScopeDispose(reset)
watch([from, to, () => session.value?.user.id], reset, { flush: 'sync' })
async function run(action: 'export' | 'read' | 'import', file?: File) {
  if (!client || !session.value || busy.value) return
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
      selectedUids.value = new Set()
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
      selectedUids.value = new Set()
      emit('changed')
    }
  } catch {
    if (!ctx.signal.aborted)
      error.value =
        action === 'read'
          ? 'Datei, Zeitraum und Format prüfen. Bis zu 500 Termine sind möglich.'
          : action === 'export'
            ? 'Export fehlgeschlagen. Bitte einen Zeitraum innerhalb eines Monats wählen.'
            : 'Import nicht bestätigt. Bitte Kalender vor einem erneuten Versuch prüfen.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <fieldset :disabled="busy" class="grid min-w-0 gap-3 text-sm">
    <p>Zeitzone · {{ zone }}</p>
    <label>Von<Input v-model="from" type="date" required /></label>
    <label>Bis einschließlich<Input v-model="to" type="date" required /></label>
    <h3 class="border-t pt-3 font-semibold">Kalender exportieren</h3>
    <p>Der Export umfasst bis zu 500 Termine innerhalb eines Monats.</p>
    <label class="flex items-center gap-2"><Checkbox v-model="personal" />Private Termine einschließen</label>
    <ExportButton format="ics" @click="run('export')">ICS herunterladen</ExportButton>
    <h3 class="border-t pt-3 font-semibold">Private Termine importieren</h3>
    <FilePicker label="ICS oder JSON auswählen" accept=".ics,.json" @select="run('read', $event)" />
    <Alert v-if="busy" tone="info">Verarbeitung läuft …</Alert>
    <Alert v-if="message" tone="success">{{ message }}</Alert>
    <Alert v-if="error" tone="destructive">{{ error }}</Alert>
    <template v-if="preview">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <p class="tabular-nums">
          Vorschau · {{ selectedEvents.length }} von {{ preview.p_events.length }}
          {{ preview.p_events.length === 1 ? 'Termin' : 'Termine' }} ausgewählt
        </p>
        <Checkbox :model-value="allSelected" @update:model-value="toggleAllUids(Boolean($event))">
          Alle auswählen
        </Checkbox>
      </div>
      <ul class="max-h-60 divide-y overflow-y-auto">
        <li
          v-for="row in preview.p_events"
          :key="row.uid"
          class="flex items-start gap-2.5 py-2 wrap-anywhere"
        >
          <Checkbox
            :model-value="selectedUids.has(row.uid)"
            :aria-label="row.title + ' importieren'"
            class="mt-0.5 min-h-6 shrink-0 gap-0"
            @update:model-value="toggleUid(row.uid)"
          />
          <div class="grid min-w-0 gap-0.5">
            <strong>{{ row.title }}</strong>
            <span>
              {{ courseTime(row.starts_at, row.time_zone) }} – {{ courseTime(row.ends_at, row.time_zone) }} ·
              {{ row.time_zone }}
            </span>
            <p v-if="row.description">{{ row.description }}</p>
          </div>
        </li>
      </ul>
      <Button :disabled="!selectedEvents.length" @click="run('import')">
        Ausgewählte Termine importieren ({{ selectedEvents.length }})
      </Button>
      <Button variant="outline" @click="reset">Abbrechen</Button>
    </template>
  </fieldset>
</template>
