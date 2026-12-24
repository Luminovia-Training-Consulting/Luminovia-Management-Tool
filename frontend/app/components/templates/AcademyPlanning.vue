<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { DateTime } from 'luxon'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Dialog from '~/components/ui/Dialog.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import {
  readPublication,
  publish,
  readSchedule,
  saveSchedule,
  candidates,
  assign,
  draftPayload,
  type ScheduleEdit,
} from '~/lib/academy-courses'
import type { CourseWorkspace } from '~/lib/course-workspace'
const props = defineProps<{ room: CourseWorkspace; disabled: boolean }>()
const emit = defineEmits<{ reload: [] }>()
const mode = ref<'publication' | 'schedule' | 'assignment'>()
const capacity = ref('')
const edit = ref<ScheduleEdit>()
const invalid = ref(false)
const filter = ref('')
const search = ref('')
const target = ref('')
const reason = ref('')
const confirm = ref(false)
const { value, status, reload, save, warning, notice, busy } = useCourseQuery(
  () => (mode.value ? JSON.stringify([props.room.id, mode.value, search.value]) : ''),
  async (ctx) => {
    if (mode.value === 'assignment')
      return { kind: 'assignment' as const, rows: await candidates(ctx, props.room, search.value) }
    if (mode.value === 'schedule')
      return { kind: 'schedule' as const, current: await readSchedule(ctx, props.room) }
    return { kind: 'publication' as const, current: await readPublication(ctx, props.room) }
  },
  { cacheKey: 'academy:planning' },
)
const candidate = computed(() =>
  value.value?.kind === 'assignment' ? value.value.rows.find((item) => item.id === target.value) : undefined,
)
watch(
  value,
  (item) => {
    invalid.value = confirm.value = false
    reason.value = target.value = ''
    edit.value = undefined
    if (item?.kind === 'publication') capacity.value = String(item.current?.capacity ?? '')
    if (item?.kind === 'schedule' && item.current) {
      const schedule = item.current
      const clock = (iso: string) =>
        DateTime.fromISO(iso, { zone: schedule.time_zone }).toFormat("yyyy-MM-dd'T'HH:mm")
      edit.value = {
        zone: schedule.time_zone,
        venue: schedule.venue,
        delivery: schedule.delivery_type,
        slots: schedule.sessions.map((original) => ({
          original,
          start: clock(original.starts_at),
          end: clock(original.ends_at),
        })),
      }
    }
  },
  { immediate: true },
)
function close() {
  if (!busy.value) {
    mode.value = undefined
    search.value = filter.value = ''
  }
}
async function submit() {
  const item = value.value
  if (!item || busy.value || warning.value || !props.room.writable || props.disabled) return
  invalid.value = false
  if (item.kind === 'schedule') {
    const current = item.current,
      fields = edit.value
    if (!current || !fields) return
    try {
      draftPayload(fields, current)
    } catch {
      invalid.value = true
      return
    }
    await save((ctx) => saveSchedule(ctx, props.room, current, fields))
  } else {
    if (!confirm.value) {
      confirm.value = true
      return
    }
    if (item.kind === 'publication') {
      const current = item.current
      if (!current) return
      await save((ctx) => publish(ctx, props.room, current, Number(capacity.value)))
    } else {
      const request = crypto.randomUUID()
      await save((ctx) => assign(ctx, props.room, item.rows, target.value, reason.value, request))
    }
  }
  if (notice.value) {
    close()
    emit('reload')
  }
}
</script>
<template>
  <div class="flex flex-wrap gap-2">
    <Button variant="outline" :disabled="disabled" @click="mode = 'publication'"
      >Veröffentlichung und Termine</Button
    >
    <Button v-if="room.writable" variant="outline" :disabled="disabled" @click="mode = 'assignment'"
      >Lehrkräfte zuweisen</Button
    >
  </div>
  <Dialog
    :open="!!mode"
    class="max-h-[92dvh] w-[min(60rem,calc(100%-2rem))]"
    :title="
      mode === 'assignment' ? 'Lehrkräfte' : mode === 'schedule' ? 'Termine bearbeiten' : 'Veröffentlichung'
    "
    :description="room.title || 'Kursverwaltung'"
    @update:open="!$event && close()"
  >
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <fieldset v-else :disabled="busy || !!warning || disabled" class="grid min-w-0 gap-4 text-sm">
      <template v-if="value.kind === 'assignment'">
        <form class="grid gap-2" @submit.prevent="search = filter.trim()">
          <label>Name der Lehrkraft<Input v-model="filter" maxlength="120" /></label
          ><Button variant="outline" type="submit">Suchen</Button>
        </form>
        <p v-if="!value.rows.length">Keine passenden Lehrkräfte.</p>
        <form v-else class="grid gap-3" @submit.prevent="submit">
          <label
            >Lehrkraft<Select v-model="target" required :disabled="confirm" @change="reason = ''"
              ><option value="" disabled>Bitte auswählen</option>
              <option v-for="row in value.rows" :key="row.id" :value="row.id">
                {{ row.name }} · {{ row.assignment_id ? 'Zugewiesen' : 'Verfügbar' }}
              </option></Select
            ></label
          >
          <label v-if="candidate?.assignment_id"
            >Begründung<Input v-model="reason" minlength="5" maxlength="1000" required :disabled="confirm"
          /></label>
          <Button
            type="submit"
            :disabled="!candidate || (!!candidate.assignment_id && Array.from(reason.trim()).length < 5)"
            >{{
              !confirm
                ? 'Zuordnung prüfen'
                : candidate?.assignment_id
                  ? 'Zuordnung aufheben'
                  : 'Lehrkraft zuweisen'
            }}</Button
          >
        </form>
      </template>
      <AsyncState v-else-if="!value.current" state="denied" @retry="reload" />
      <template v-else-if="value.kind === 'publication'">
        <p>
          {{
            value.current.published
              ? 'Veröffentlicht · ' + value.current.capacity + ' Plätze'
              : 'Noch nicht veröffentlicht'
          }}
        </p>
        <template v-if="room.writable">
          <Button v-if="!value.current.published" variant="outline" @click="mode = 'schedule'"
            >Termine bearbeiten</Button
          >
          <form class="grid gap-3" @submit.prevent="submit">
            <label
              >Teilnahmeplätze<Input
                v-model="capacity"
                inputmode="numeric"
                pattern="[1-9][0-9]{0,3}|10000"
                title="1 bis 10.000 Plätze"
                required
                :disabled="confirm"
            /></label>
            <Button type="submit" :disabled="Number(capacity) === value.current.capacity">{{
              !confirm
                ? 'Angaben prüfen'
                : value.current.published
                  ? 'Kapazität ändern'
                  : 'Kurs veröffentlichen'
            }}</Button>
          </form>
        </template></template
      >
      <form v-else-if="edit" class="grid min-w-0 gap-3" @submit.prevent="submit">
        <label>Zeitzone<Input v-model="edit.zone" required /></label>
        <label
          >Format<Select v-model="edit.delivery"
            ><option value="online">Online</option>
            <option value="onsite">Vor Ort</option></Select
          ></label
        >
        <label>Veranstaltungsort<Input v-model="edit.venue" maxlength="500" /></label>
        <CourseSessionFields v-model="edit.slots" :time-zone="edit.zone" />
        <p v-if="invalid" role="alert" class="text-danger">
          Bitte Zeitzone, Zeitangaben und Überschneidungen prüfen.
        </p>
        <Button type="submit">Termine speichern</Button>
      </form>
      <div v-else-if="value.kind === 'schedule'" class="grid gap-3">
        <Alert tone="warning" role="alert">
          Die Termindaten konnten nicht initialisiert werden. Bitte lade den aktuellen Stand neu.
        </Alert>
        <Button variant="outline" class="justify-self-start" @click="reload">Neu laden</Button>
      </div>
      <Button v-if="confirm" variant="ghost" @click="confirm = false">Zurück</Button>
    </fieldset>
  </Dialog>
</template>
