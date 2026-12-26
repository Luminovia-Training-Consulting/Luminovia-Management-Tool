<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { validZone } from '../../../shared/courses/dates'
import { instant, localMinute } from '~/lib/agenda-command'
import {
  type AttendanceRegister,
  type AttendanceRow,
  type RegisterEdit,
  registerChange,
} from '~/lib/course-attendance'
import { localTime } from '~/lib/course-clock'
import { courseTime } from '~/lib/course-library'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
const props = defineProps<{ data: AttendanceRegister; disabled: boolean }>()
const emit = defineEmits<{
  save: [row: AttendanceRow, edit: RegisterEdit]
  bulkMarkPresent: [rows: AttendanceRow[]]
}>()
type StatusFilter = 'all' | 'open' | 'present' | 'excused' | 'absent'
const courseZone = computed(() =>
  props.data.time_zone && validZone(props.data.time_zone) ? props.data.time_zone : 'UTC',
)
function formatInCourseZone(iso: string | null): string {
  return iso ? localMinute(new Date(iso), courseZone.value) : ''
}
const labels = { present: 'Anwesend', absent: 'Abwesend', excused: 'Entschuldigt' }
const statusItems: PortalSelectItem[] = Object.entries(labels).map(([value, label]) =>
  selectItem(label, value),
)
function statusColor(value: AttendanceRow['status']): 'success' | 'error' | 'warning' | 'neutral' {
  if (value === 'present') return 'success'
  if (value === 'absent') return 'error'
  if (value === 'excused') return 'warning'
  return 'neutral'
}
const current = ref('')
const search = ref('')
const statusFilter = ref<StatusFilter>('all')
const invalid = ref(false)
const edit = ref<RegisterEdit>()
watch(
  () => props.data.session_id,
  () => {
    current.value = ''
    edit.value = undefined
    invalid.value = false
    search.value = ''
    statusFilter.value = 'all'
  },
)
const started = computed(() => Date.parse(props.data.starts_at) <= Date.now())
const openRows = computed(() => props.data.rows.filter((row) => !row.status && row.version === 0))
const filterCounts = computed(() => {
  let open = 0
  let present = 0
  let excused = 0
  let absent = 0
  for (const row of props.data.rows) {
    if (!row.status) open++
    else if (row.status === 'present') present++
    else if (row.status === 'excused') excused++
    else if (row.status === 'absent') absent++
  }
  return { all: props.data.rows.length, open, present, excused, absent }
})
const filterPills = computed<{ value: StatusFilter; label: string; count: number }[]>(() => [
  { value: 'all', label: 'Alle', count: filterCounts.value.all },
  { value: 'open', label: 'Offen', count: filterCounts.value.open },
  { value: 'present', label: 'Anwesend', count: filterCounts.value.present },
  { value: 'excused', label: 'Entschuldigt', count: filterCounts.value.excused },
  { value: 'absent', label: 'Abwesend', count: filterCounts.value.absent },
])
const filteredRows = computed(() => {
  const term = search.value.trim().toLowerCase()
  return props.data.rows.filter((person) => {
    if (statusFilter.value === 'open' && person.status !== null) return false
    if (
      statusFilter.value !== 'all' &&
      statusFilter.value !== 'open' &&
      person.status !== statusFilter.value
    ) {
      return false
    }
    return !term || person.name.toLowerCase().includes(term)
  })
})
function start(row: AttendanceRow) {
  current.value = row.user_id
  invalid.value = false
  edit.value = {
    status: row.status ?? '',
    arrival: formatInCourseZone(row.arrival_at),
    departure: formatInCourseZone(row.departure_at),
    note: row.note,
    reason: '',
  }
}
function quickMark(row: AttendanceRow, status: 'present' | 'excused' | 'absent') {
  if (!started.value || props.disabled || row.version !== 0) return
  const payload: RegisterEdit = {
    status,
    arrival: '',
    departure: '',
    note: row.note,
    reason: '',
  }
  try {
    registerChange(props.data, row, payload)
  } catch {
    start(row)
    return
  }
  emit('save', row, payload)
}
function bridgeTimestamp(value: string, original: string | null): string {
  if (!value) return ''
  if (value === formatInCourseZone(original)) return localTime(original)
  // course-attendance.ts/course-clock.ts still parse emitted strings in browser local TZ.
  return localMinute(new Date(instant(value, courseZone.value)))
}
function save(row: AttendanceRow) {
  if (!edit.value) return
  let bridged: RegisterEdit
  try {
    const present = edit.value.status === 'present'
    if (present) {
      const startMs = Date.parse(props.data.starts_at)
      const endMs = Date.parse(props.data.ends_at)
      const resolveInstant = (value: string, original: string | null): string | null =>
        !value ? null : value === formatInCourseZone(original) ? original : instant(value, courseZone.value)
      const arrivalIso = resolveInstant(edit.value.arrival, row.arrival_at)
      const departureIso = resolveInstant(edit.value.departure, row.departure_at)
      const arrivalMs = arrivalIso ? Date.parse(arrivalIso) : startMs
      const departureMs = departureIso ? Date.parse(departureIso) : endMs
      if (
        startMs > Date.now() ||
        arrivalMs < startMs - 3_600_000 ||
        departureMs > endMs + 3_600_000 ||
        arrivalMs > endMs ||
        departureMs < startMs ||
        departureMs < arrivalMs
      ) {
        invalid.value = true
        return
      }
    }
    bridged = {
      ...edit.value,
      arrival: present ? bridgeTimestamp(edit.value.arrival, row.arrival_at) : '',
      departure: present ? bridgeTimestamp(edit.value.departure, row.departure_at) : '',
    }
    registerChange(props.data, row, bridged)
  } catch {
    invalid.value = true
    return
  }
  invalid.value = false
  emit('save', row, bridged)
}
</script>
<template>
  <fieldset class="grid min-w-0 gap-3" :disabled="disabled">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <p>{{ data.rows.length }} Teilnehmende · {{ data.rows.filter((row) => row.status).length }} erfasst</p>
      <UButton
        v-if="started && openRows.length"
        size="sm"
        color="primary"
        variant="soft"
        class="rounded-full"
        :disabled="disabled"
        @click="emit('bulkMarkPresent', openRows)"
      >
        Alle offenen als anwesend markieren ({{ openRows.length }})
      </UButton>
    </div>
    <p v-if="!started" class="text-xs text-muted">Ab Terminbeginn erfassbar. Dann bitte aktualisieren.</p>
    <div v-if="data.rows.length" class="flex flex-wrap gap-1.5" role="group" aria-label="Anwesenheitsstatus">
      <UButton
        v-for="pill in filterPills"
        :key="pill.value"
        size="sm"
        class="rounded-full tabular-nums"
        :color="statusFilter === pill.value ? 'primary' : 'neutral'"
        :variant="statusFilter === pill.value ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === pill.value"
        @click="statusFilter = pill.value"
      >
        {{ pill.label }} ({{ pill.count }})
      </UButton>
    </div>
    <SearchField v-if="data.rows.length > 5" label="Namenssuche" placeholder="Name suchen" v-model="search" />
    <p v-if="data.rows.length && !filteredRows.length" class="text-xs text-muted">
      Keine Teilnehmenden für die aktuelle Filterung gefunden.
    </p>
    <div
      v-for="row in filteredRows"
      :key="row.user_id"
      class="grid min-w-0 gap-2 border-t border-hairline pt-2"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2 wrap-anywhere">
          <span class="font-medium">{{ row.name }}</span>
          <UBadge :color="statusColor(row.status)" :variant="row.status ? 'subtle' : 'soft'">
            {{ row.status ? labels[row.status] : 'Offen' }}
          </UBadge>
        </div>
        <div v-if="started && current !== row.user_id" class="flex flex-wrap items-center gap-1.5">
          <template v-if="!row.version">
            <UButton
              size="sm"
              color="primary"
              variant="soft"
              class="rounded-full"
              @click="quickMark(row, 'present')"
            >
              Anwesend
            </UButton>
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              @click="quickMark(row, 'excused')"
            >
              Entschuldigt
            </UButton>
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              @click="quickMark(row, 'absent')"
            >
              Abwesend
            </UButton>
          </template>
          <UButton size="sm" color="neutral" variant="ghost" class="rounded-full" @click="start(row)">
            {{ row.version ? 'Korrigieren' : 'Details' }}
          </UButton>
        </div>
      </div>
      <p v-if="row.note" class="text-muted wrap-anywhere">{{ row.note }}</p>
      <form v-if="current === row.user_id && edit" class="grid min-w-0 gap-3" @submit.prevent="save(row)">
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Status</span>
          <USelect
            :model-value="edit.status || undefined"
            :items="statusItems"
            value-key="value"
            label-key="label"
            placeholder="Bitte wählen"
            required
            class="w-full"
            @update:model-value="edit.status = fromSelectValue($event)"
          />
        </label>
        <template v-if="edit.status === 'present'">
          <p class="text-xs text-muted">
            Ortszeit · {{ courseZone }}. Leere Felder übernehmen Beginn und Ende des Termins.
          </p>
          <label class="grid gap-1 text-sm">
            <span class="font-medium">Ankunft</span>
            <UInput type="datetime-local" v-model="edit.arrival" class="w-full" />
          </label>
          <label class="grid gap-1 text-sm">
            <span class="font-medium">Abreise</span>
            <UInput type="datetime-local" v-model="edit.departure" class="w-full" />
          </label>
        </template>
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Interne Notiz</span>
          <UTextarea v-model="edit.note" maxlength="1000" class="w-full" />
        </label>
        <label v-if="row.version" class="grid gap-1 text-sm">
          <span class="font-medium">Korrekturgrund</span>
          <UInput v-model="edit.reason" required minlength="3" maxlength="500" class="w-full" />
        </label>
        <UAlert
          v-if="invalid"
          color="error"
          variant="soft"
          role="alert"
          description="Bitte Zeitraum und Korrekturgrund prüfen. Ankunft und Abreise dürfen höchstens eine Stunde außerhalb des Termins liegen."
        />
        <div class="flex flex-wrap gap-2">
          <UButton type="submit" size="sm">Anwesenheit speichern</UButton>
          <UButton type="button" size="sm" color="neutral" variant="outline" @click="current = ''"
            >Abbrechen</UButton
          >
        </div>
      </form>
    </div>
    <PortalDisclosure v-if="data.history.length" label="Korrekturen">
      <p v-for="entry in data.history" :key="entry.id" class="wrap-anywhere">
        {{ courseTime(entry.created_at, courseZone) }} ·
        {{ data.rows.find((row) => row.user_id === entry.user_id)?.name }} · {{ entry.reason }}
      </p>
    </PortalDisclosure>
  </fieldset>
</template>
