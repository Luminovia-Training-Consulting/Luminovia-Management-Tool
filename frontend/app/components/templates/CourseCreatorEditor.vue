<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { calendarCourseSchedule } from '../../../shared/calendar/course-calendar-link'
import CoursePresetPicker from './CoursePresetPicker.vue'
import { adoptTime, type Adoption } from '~/lib/course-presets'
import type { Installation } from '~/lib/installation'
import {
  choices,
  draftWriter,
  drafts,
  freshSnapshot,
  type CreatorContext,
  type CreatorOptions,
  type CreatorSnapshot,
  type Draft,
} from '~/lib/course-creator'
import type { Options } from '~/lib/academy-courses'
import Button from '~/components/ui/Button.vue'
import CourseCreatorForm from '~/components/organisms/CourseCreatorForm.vue'

const props = defineProps<{
  ctx: CreatorContext
  draftId: string
  fresh: boolean
  flags: Installation
  initialOptions?: Options
  planFrom: string | null
  planUntil: string | null
  planZone: string | null
}>()

const busy = defineModel<boolean>('busy', { required: true })
const saving = defineModel<boolean>('saving', { required: true })
const dirty = defineModel<boolean>('dirty', { required: true })
const error = defineModel<string>('error', { required: true })
const stage = defineModel<'ready' | 'loading' | 'unavailable' | 'denied'>('stage', { required: true })

const emit = defineEmits<{ openCourse: [run: string] }>()

const editor = ref<CreatorSnapshot>()
const saved = shallowRef<Draft>()
const options = shallowRef<CreatorOptions>()
const status = ref('')
const conflict = ref(false)
const confirmed = ref('')
let writer: ReturnType<typeof draftWriter> | undefined
let timer: ReturnType<typeof setTimeout> | undefined
let generation = 0

const isDirty = computed(() => !!editor.value && JSON.stringify(editor.value) !== confirmed.value)
watch(isDirty, (value) => {
  dirty.value = value
})

function applyPreset(value: Adoption) {
  const run = editor.value?.run
  if (!run || run.organisation_id !== value.selection.organisation_id || props.flags.academy) return
  if (value.zone) run.time_zone = value.zone
  if (value.delivery) run.delivery_type = value.delivery
  if (value.times)
    for (const slot of run.sessions) {
      slot.starts_at = adoptTime(slot.starts_at, value.selection.starts_at)
      slot.ends_at = adoptTime(slot.ends_at, value.selection.ends_at)
    }
  run.operational_preset = value.selection
}

watch(
  [() => props.ctx, () => props.draftId, () => props.fresh],
  (_, __, cleanup) => {
    cleanup(() => clearTimeout(timer))
    clearTimeout(timer)
    editor.value = undefined
    writer = saved.value = options.value = undefined
    error.value = confirmed.value = status.value = ''
    busy.value = saving.value = conflict.value = dirty.value = false
    stage.value = 'loading'
    const request = props.ctx
    const id = props.draftId
    void drafts(request, id)
      .then(async (rows) => {
        if (request.signal.aborted) return
        const row = rows[0]
        if (
          (!row && !props.fresh) ||
          row?.state === 'discarded' ||
          (row?.state === 'editing' && !row.payload)
        )
          throw new Error('denied')
        saved.value = row
        if (row?.state !== 'created') {
          const selection = props.initialOptions ?? (await choices(request))
          if (request.signal.aborted) return
          options.value = selection
          writer = draftWriter(request, id, row)
          const data = row?.payload ? structuredClone(row.payload) : freshSnapshot()
          if (props.fresh && !row) {
            const schedule = calendarCourseSchedule(props.planFrom, props.planUntil, props.planZone)
            if (schedule) {
              data.run.time_zone = schedule.time_zone
              data.run.sessions = [{ starts_at: schedule.starts_at, ends_at: schedule.ends_at }]
            }
          }
          confirmed.value = JSON.stringify(data)
          editor.value = data
          status.value = row ? 'Gespeicherter Entwurf' : 'Noch nicht gespeichert'
        }
        stage.value = 'ready'
      })
      .catch((reason) => {
        if (!request.signal.aborted)
          stage.value = reason.message === 'denied' || reason.code === '42501' ? 'denied' : 'unavailable'
      })
  },
  { immediate: true, flush: 'sync' },
)

onScopeDispose(() => clearTimeout(timer))

watch(
  editor,
  () => {
    clearTimeout(timer)
    if (!isDirty.value || conflict.value) return
    status.value = 'Ungespeicherte Änderungen'
    timer = setTimeout(() => void write(false), 950)
  },
  { deep: true },
)

async function write(create: boolean) {
  const request = props.ctx
  if (!editor.value || !writer || busy.value || conflict.value) return
  clearTimeout(timer)
  const sequence = ++generation
  busy.value = create
  saving.value = true
  status.value = 'Speichern …'
  error.value = ''
  const current = JSON.stringify(editor.value)
  try {
    const run = await writer(editor.value, create ? options.value : undefined)
    if (request.signal.aborted) return
    confirmed.value = current
    status.value =
      JSON.stringify(editor.value) !== current ? 'Ungespeicherte Änderungen' : 'Entwurf gespeichert'
    if (run) {
      busy.value = saving.value = false
      emit('openCourse', run)
    }
  } catch (reason) {
    if (request.signal.aborted) return
    conflict.value = !!reason && typeof reason === 'object' && 'code' in reason && reason.code === '40001'
    error.value = conflict.value
      ? 'Dieser Entwurf wurde inzwischen geändert. Bitte den aktuellen Stand laden.'
      : reason instanceof z.ZodError ||
          (reason instanceof Error &&
            ['invalid_time', 'zone', 'template', 'organisation', 'preset'].includes(reason.message))
        ? 'Bitte Auswahl, Zeitzone, Termine und Pflichtfelder prüfen. Termine dürfen sich nicht überschneiden.'
        : 'Keine Bestätigung erhalten. Erneut versuchen oder gespeicherten Stand prüfen.'
    status.value = ''
  } finally {
    if (!request.signal.aborted && sequence === generation) busy.value = saving.value = false
  }
}

async function search(org: string, title: string) {
  const request = props.ctx
  if (busy.value || !options.value) return
  busy.value = true
  error.value = ''
  try {
    const result = await choices(request, org, title, options.value)
    if (!request.signal.aborted) options.value = result
  } catch {
    if (!request.signal.aborted) error.value = 'Auswahl konnte nicht geladen werden.'
  } finally {
    if (!request.signal.aborted) busy.value = false
  }
}
</script>

<template>
  <template v-if="stage === 'ready'">
    <Button v-if="saved?.course_run_id" @click="$emit('openCourse', saved.course_run_id)"
      >Angelegten Kurs öffnen</Button
    >
    <CourseCreatorForm
      v-else-if="editor && options"
      v-model="editor"
      :options="options"
      :academy="flags.academy"
      :enquiry="!!saved?.from_enquiry"
      :locked="busy || conflict"
      :saving="saving"
      :status="status"
      @save="write(false)"
      @create="write(true)"
      @search="search"
    >
      <CoursePresetPicker
        v-if="!flags.academy && editor.run.organisation_id"
        :key="editor.run.organisation_id"
        :company="editor.run.organisation_id"
        :applied="editor.run.operational_preset"
        @apply="applyPreset"
        @clear="editor.run.operational_preset = null"
      />
    </CourseCreatorForm>
  </template>
</template>
