<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, ref, watch } from 'vue'
import {
  type AttendanceRegister,
  type AttendanceRow,
  type RegisterEdit,
  registerChange,
} from '~/lib/course-attendance'
import { localTime } from '~/lib/course-clock'
import { courseTime } from '~/lib/course-library'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import SearchField from '~/components/atoms/SearchField.vue'
const props = defineProps<{ data: AttendanceRegister; disabled: boolean }>()
const emit = defineEmits<{
  save: [row: AttendanceRow, edit: RegisterEdit]
  bulkMarkPresent: [rows: AttendanceRow[]]
}>()
type StatusFilter = 'all' | 'open' | 'present' | 'excused' | 'absent'
const labels = { present: 'Anwesend', absent: 'Abwesend', excused: 'Entschuldigt' }
function statusVariant(value: AttendanceRow['status']) {
  if (value === 'present') return 'success'
  if (value === 'absent') return 'destructive'
  if (value === 'excused') return 'warning'
  return 'secondary'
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
    arrival: localTime(row.arrival_at),
    departure: localTime(row.departure_at),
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
function save(row: AttendanceRow) {
  if (!edit.value) return
  try {
    registerChange(props.data, row, edit.value)
  } catch {
    invalid.value = true
    return
  }
  invalid.value = false
  emit('save', row, { ...edit.value })
}
</script>
<template>
  <fieldset class="grid min-w-0 gap-3" :disabled="disabled">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <p>{{ data.rows.length }} Teilnehmende · {{ data.rows.filter((row) => row.status).length }} erfasst</p>
      <Button
        v-if="started && openRows.length"
        size="sm"
        variant="tinted"
        shape="pill"
        :disabled="disabled"
        @click="emit('bulkMarkPresent', openRows)"
      >
        Alle offenen als anwesend markieren ({{ openRows.length }})
      </Button>
    </div>
    <p v-if="!started" class="text-xs text-muted-foreground">
      Ab Terminbeginn erfassbar. Dann bitte aktualisieren.
    </p>
    <div v-if="data.rows.length" class="flex flex-wrap gap-1.5" role="group" aria-label="Anwesenheitsstatus">
      <Button
        v-for="pill in filterPills"
        :key="pill.value"
        size="sm"
        shape="pill"
        class="tabular-nums"
        :variant="statusFilter === pill.value ? 'default' : 'outline'"
        :aria-pressed="statusFilter === pill.value"
        @click="statusFilter = pill.value"
      >
        {{ pill.label }} ({{ pill.count }})
      </Button>
    </div>
    <SearchField v-if="data.rows.length > 5" label="Namenssuche" placeholder="Name suchen" v-model="search" />
    <p v-if="data.rows.length && !filteredRows.length" class="text-xs text-muted-foreground">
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
          <Badge :variant="statusVariant(row.status)">
            {{ row.status ? labels[row.status] : 'Offen' }}
          </Badge>
        </div>
        <div v-if="started && current !== row.user_id" class="flex flex-wrap items-center gap-1.5">
          <template v-if="!row.version">
            <Button size="sm" variant="tinted" shape="pill" @click="quickMark(row, 'present')">
              Anwesend
            </Button>
            <Button size="sm" variant="outline" shape="pill" @click="quickMark(row, 'excused')">
              Entschuldigt
            </Button>
            <Button size="sm" variant="outline" shape="pill" @click="quickMark(row, 'absent')">
              Abwesend
            </Button>
          </template>
          <Button size="sm" variant="ghost" shape="pill" @click="start(row)">{{
            row.version ? 'Korrigieren' : 'Details'
          }}</Button>
        </div>
      </div>
      <p v-if="row.note" class="text-muted-foreground wrap-anywhere">{{ row.note }}</p>
      <form v-if="current === row.user_id && edit" class="grid min-w-0 gap-3" @submit.prevent="save(row)">
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Status</span>
          <Select v-model="edit.status" required>
            <option value="">Bitte wählen</option>
            <option v-for="(label, key) in labels" :key="key" :value="key">{{ label }}</option>
          </Select>
        </label>
        <template v-if="edit.status === 'present'">
          <p class="text-xs text-muted-foreground">
            Ortszeit dieses Geräts. Leere Felder übernehmen Beginn und Ende des Termins.
          </p>
          <label class="grid gap-1 text-sm">
            <span class="font-medium">Ankunft</span>
            <Input type="datetime-local" v-model="edit.arrival" />
          </label>
          <label class="grid gap-1 text-sm">
            <span class="font-medium">Abreise</span>
            <Input type="datetime-local" v-model="edit.departure" />
          </label>
        </template>
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Interne Notiz</span>
          <Textarea v-model="edit.note" maxlength="1000" />
        </label>
        <label v-if="row.version" class="grid gap-1 text-sm">
          <span class="font-medium">Korrekturgrund</span>
          <Input v-model="edit.reason" required minlength="3" maxlength="500" />
        </label>
        <Alert v-if="invalid" tone="destructive">
          Bitte Zeitraum und Korrekturgrund prüfen. Ankunft und Abreise dürfen höchstens eine Stunde außerhalb
          des Termins liegen.
        </Alert>
        <div class="flex flex-wrap gap-2">
          <Button type="submit" size="sm">Anwesenheit speichern</Button>
          <Button size="sm" variant="outline" @click="current = ''">Abbrechen</Button>
        </div>
      </form>
    </div>
    <Disclosure v-if="data.history.length" label="Korrekturen">
      <p v-for="entry in data.history" :key="entry.id" class="wrap-anywhere">
        {{ courseTime(entry.created_at, data.time_zone) }} ·
        {{ data.rows.find((row) => row.user_id === entry.user_id)?.name }} · {{ entry.reason }}
      </p>
    </Disclosure>
  </fieldset>
</template>
