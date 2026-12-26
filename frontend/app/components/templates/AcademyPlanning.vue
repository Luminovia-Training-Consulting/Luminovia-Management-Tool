<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { parseIsoOffsetEpochMs, validZone } from '../../../shared/courses/instants'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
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
import { safeRandomUuid } from '~/lib/random-uuid'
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
const candidateItems = computed<PortalSelectItem[]>(() =>
  value.value?.kind === 'assignment'
    ? [
        selectItem('Bitte auswählen', '', true),
        ...value.value.rows.map((row) =>
          selectItem(`${row.name} · ${row.assignment_id ? 'Zugewiesen' : 'Verfügbar'}`, row.id),
        ),
      ]
    : [],
)
const deliveryItems: PortalSelectItem[] = [selectItem('Online', 'online'), selectItem('Vor Ort', 'onsite')]
function onTargetChange(raw: unknown) {
  target.value = fromSelectValue(raw)
  reason.value = ''
}
function onDeliveryChange(raw: unknown) {
  const next = fromSelectValue(raw)
  if (edit.value && (next === 'online' || next === 'onsite')) {
    edit.value.delivery = next
  }
}
watch(
  value,
  (item) => {
    invalid.value = confirm.value = false
    reason.value = target.value = ''
    edit.value = undefined
    if (item?.kind === 'publication') capacity.value = String(item.current?.capacity ?? '')
    if (item?.kind === 'schedule' && item.current) {
      const schedule = item.current
      const clock = (iso: string) => {
        const ms =
          parseIsoOffsetEpochMs(iso) ?? (/[zZ]|[+-]\d{2}:\d{2}$/.test(iso) ? Number.NaN : Date.parse(iso))
        if (!Number.isFinite(ms) || !validZone(schedule.time_zone)) return ''
        const parts = getDateTimeFormatter('en-US', {
          timeZone: schedule.time_zone,
          hourCycle: 'h23',
          year: 'numeric',
          month: '2-digit',
          day: '2-digit',
          hour: '2-digit',
          minute: '2-digit',
        }).formatToParts(ms)
        let year = ''
        let month = ''
        let day = ''
        let hour = ''
        let minute = ''
        for (const part of parts) {
          if (part.type === 'year') year = part.value
          else if (part.type === 'month') month = part.value
          else if (part.type === 'day') day = part.value
          else if (part.type === 'hour') hour = part.value
          else if (part.type === 'minute') minute = part.value
        }
        return `${year}-${month}-${day}T${hour === '24' ? '00' : hour}:${minute}`
      }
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
      const request = safeRandomUuid()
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
    <UButton color="neutral" variant="outline" :disabled="disabled" @click="mode = 'publication'"
      >Veröffentlichung und Termine</UButton
    >
    <UButton
      v-if="room.writable"
      color="neutral"
      variant="outline"
      :disabled="disabled"
      @click="mode = 'assignment'"
      >Lehrkräfte zuweisen</UButton
    >
  </div>
  <UModal
    :open="!!mode"
    :dismissible="!busy"
    :close="!busy"
    :title="
      mode === 'assignment' ? 'Lehrkräfte' : mode === 'schedule' ? 'Termine bearbeiten' : 'Veröffentlichung'
    "
    :description="room.title || 'Kursverwaltung'"
    :ui="{ content: 'max-h-[92dvh] w-[min(60rem,calc(100%-2rem))] max-w-none' }"
    @update:open="!$event && !busy && close()"
  >
    <template #body>
      <div class="grid min-w-0 gap-4">
        <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
        <AsyncState v-if="!value" :state="status" @retry="reload" />
        <fieldset v-else :disabled="busy || !!warning || disabled" class="grid min-w-0 gap-4 text-sm">
          <template v-if="value.kind === 'assignment'">
            <form class="grid gap-2" @submit.prevent="search = filter.trim()">
              <label
                >Name der Lehrkraft<UInput
                  :model-value="filter"
                  maxlength="120"
                  @update:model-value="filter = String($event ?? '')"
              /></label>
              <UButton color="neutral" variant="outline" type="submit">Suchen</UButton>
            </form>
            <p v-if="!value.rows.length">Keine passenden Lehrkräfte.</p>
            <form v-else class="grid gap-3" @submit.prevent="submit">
              <label
                >Lehrkraft<USelect
                  :model-value="toSelectValue(target)"
                  :items="candidateItems"
                  value-key="value"
                  label-key="label"
                  required
                  :disabled="confirm"
                  @update:model-value="onTargetChange"
              /></label>
              <label v-if="candidate?.assignment_id"
                >Begründung<UInput
                  :model-value="reason"
                  minlength="5"
                  maxlength="1000"
                  required
                  :disabled="confirm"
                  @update:model-value="reason = String($event ?? '')"
              /></label>
              <UButton
                type="submit"
                color="primary"
                :disabled="!candidate || (!!candidate.assignment_id && Array.from(reason.trim()).length < 5)"
                >{{
                  !confirm
                    ? 'Zuordnung prüfen'
                    : candidate?.assignment_id
                      ? 'Zuordnung aufheben'
                      : 'Lehrkraft zuweisen'
                }}</UButton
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
              <UButton
                v-if="!value.current.published"
                color="neutral"
                variant="outline"
                @click="mode = 'schedule'"
                >Termine bearbeiten</UButton
              >
              <form class="grid gap-3" @submit.prevent="submit">
                <label
                  >Teilnahmeplätze<UInput
                    :model-value="capacity"
                    inputmode="numeric"
                    pattern="[1-9][0-9]{0,3}|10000"
                    title="1 bis 10.000 Plätze"
                    required
                    :disabled="confirm"
                    @update:model-value="capacity = String($event ?? '')"
                /></label>
                <UButton
                  type="submit"
                  color="primary"
                  :disabled="Number(capacity) === value.current.capacity"
                  >{{
                    !confirm
                      ? 'Angaben prüfen'
                      : value.current.published
                        ? 'Kapazität ändern'
                        : 'Kurs veröffentlichen'
                  }}</UButton
                >
              </form>
            </template>
          </template>
          <form v-else-if="edit" class="grid min-w-0 gap-3" @submit.prevent="submit">
            <label
              >Zeitzone<UInput
                :model-value="edit.zone"
                required
                @update:model-value="edit.zone = String($event ?? '')"
            /></label>
            <label
              >Format<USelect
                :model-value="edit.delivery"
                :items="deliveryItems"
                value-key="value"
                label-key="label"
                @update:model-value="onDeliveryChange"
            /></label>
            <label
              >Veranstaltungsort<UInput
                :model-value="edit.venue"
                maxlength="500"
                @update:model-value="edit.venue = String($event ?? '')"
            /></label>
            <CourseSessionFields v-model="edit.slots" :time-zone="edit.zone" />
            <p v-if="invalid" role="alert" class="text-danger">
              Bitte Zeitzone, Zeitangaben und Überschneidungen prüfen.
            </p>
            <UButton type="submit" color="primary">Termine speichern</UButton>
          </form>
          <div v-else-if="value.kind === 'schedule'" class="grid gap-3">
            <UAlert
              color="warning"
              variant="subtle"
              role="alert"
              description="Die Termindaten konnten nicht initialisiert werden. Bitte lade den aktuellen Stand neu."
            />
            <UButton color="neutral" variant="outline" class="justify-self-start" @click="reload">
              Neu laden
            </UButton>
          </div>
          <UButton v-if="confirm" color="neutral" variant="ghost" @click="confirm = false">Zurück</UButton>
        </fieldset>
      </div>
    </template>
  </UModal>
</template>
