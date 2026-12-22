<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { ref } from 'vue'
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
const emit = defineEmits<{ save: [row: AttendanceRow, edit: RegisterEdit] }>()
const labels = { present: 'Anwesend', absent: 'Abwesend', excused: 'Entschuldigt' }
function statusVariant(value: AttendanceRow['status']) {
  if (value === 'present') return 'success'
  if (value === 'absent') return 'destructive'
  if (value === 'excused') return 'warning'
  return 'secondary'
}
const current = ref('')
const search = ref('')
const invalid = ref(false)
const edit = ref<RegisterEdit>()
const started = Date.parse(props.data.starts_at) <= Date.now()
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
    <p>{{ data.rows.length }} Teilnehmende · {{ data.rows.filter((row) => row.status).length }} erfasst</p>
    <p v-if="!started" class="text-xs text-muted-foreground">
      Ab Terminbeginn erfassbar. Dann bitte aktualisieren.
    </p>
    <SearchField v-if="data.rows.length > 5" label="Namenssuche" placeholder="Name suchen" v-model="search" />
    <div
      v-for="row in data.rows.filter((person) =>
        person.name.toLowerCase().includes(search.trim().toLowerCase()),
      )"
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
        <Button v-if="started && current !== row.user_id" size="sm" variant="outline" @click="start(row)">{{
          row.version ? 'Korrigieren' : 'Erfassen'
        }}</Button>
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
