<script setup lang="ts">
import { onScopeDispose, ref, shallowRef, toRaw, watch } from 'vue'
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
let autoSaveTimer: ReturnType<typeof setTimeout> | undefined
let dirtyCheckTimer: ReturnType<typeof setTimeout> | undefined
let generation = 0
let hydrationEpoch = 0
let autoSaveSeq = 0
let inFlightWrite: Promise<void> | undefined
let suppressWatchRef: CreatorSnapshot | undefined

function clearPendingTimers() {
  if (autoSaveTimer) {
    clearTimeout(autoSaveTimer)
    autoSaveTimer = undefined
  }
  if (dirtyCheckTimer) {
    clearTimeout(dirtyCheckTimer)
    dirtyCheckTimer = undefined
  }
}

function scheduleDirtyReconcile(epoch: number) {
  if (dirtyCheckTimer) clearTimeout(dirtyCheckTimer)
  dirtyCheckTimer = setTimeout(() => {
    dirtyCheckTimer = undefined
    if (epoch !== hydrationEpoch || !editor.value) return
    const nextDirty = JSON.stringify(editor.value) !== confirmed.value
    dirty.value = nextDirty
    if (!nextDirty && !saving.value && !busy.value && !conflict.value) {
      status.value = saved.value ? 'Gespeicherter Entwurf' : 'Noch nicht gespeichert'
    }
  }, 250)
}

function scheduleAutoSave(epoch: number) {
  if (autoSaveTimer) clearTimeout(autoSaveTimer)
  const token = ++autoSaveSeq
  autoSaveTimer = setTimeout(() => {
    autoSaveTimer = undefined
    if (epoch !== hydrationEpoch || token !== autoSaveSeq || conflict.value || !dirty.value) return
    if (inFlightWrite || busy.value || saving.value) {
      scheduleAutoSave(epoch)
      return
    }
    void write(false, true)
  }, 950)
}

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
    cleanup(clearPendingTimers)
    clearPendingTimers()
    hydrationEpoch++
    autoSaveSeq++
    inFlightWrite = undefined
    suppressWatchRef = undefined
    editor.value = undefined
    writer = saved.value = options.value = undefined
    error.value = confirmed.value = status.value = ''
    busy.value = saving.value = conflict.value = dirty.value = false
    stage.value = 'loading'
    const epoch = hydrationEpoch
    const request = props.ctx
    const id = props.draftId
    void drafts(request, id)
      .then(async (rows) => {
        if (request.signal.aborted || epoch !== hydrationEpoch) return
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
          if (request.signal.aborted || epoch !== hydrationEpoch) return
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
          suppressWatchRef = data
          editor.value = data
          dirty.value = false
          status.value = row ? 'Gespeicherter Entwurf' : 'Noch nicht gespeichert'
        }
        stage.value = 'ready'
      })
      .catch((reason) => {
        if (!request.signal.aborted && epoch === hydrationEpoch)
          stage.value = reason.message === 'denied' || reason.code === '42501' ? 'denied' : 'unavailable'
      })
  },
  { immediate: true, flush: 'sync' },
)

onScopeDispose(clearPendingTimers)

watch(
  editor,
  () => {
    if (!editor.value || conflict.value) return
    if (toRaw(editor.value) === suppressWatchRef) {
      suppressWatchRef = undefined
      return
    }
    const epoch = hydrationEpoch
    dirty.value = true
    if (!saving.value && !busy.value) {
      status.value = 'Ungespeicherte Änderungen'
    }
    scheduleDirtyReconcile(epoch)
    scheduleAutoSave(epoch)
  },
  { deep: true },
)

async function write(create: boolean, isAutoSave = false) {
  const request = props.ctx
  const epoch = hydrationEpoch
  if (!editor.value || !writer || conflict.value) return

  if (!isAutoSave) {
    // Manual save/create cancels any pending auto-save and waits for any in-flight save to settle first.
    clearPendingTimers()
    autoSaveSeq++
    if (busy.value) return
    if (create) busy.value = true
    if (inFlightWrite) {
      await inFlightWrite
      if (request.signal.aborted || epoch !== hydrationEpoch || !editor.value || !writer || conflict.value) {
        if (!request.signal.aborted && epoch === hydrationEpoch && create) busy.value = false
        return
      }
      if (!create && JSON.stringify(editor.value) === confirmed.value && !error.value) {
        dirty.value = false
        status.value = 'Entwurf gespeichert'
        return
      }
    }
  } else if (busy.value || saving.value || inFlightWrite) {
    return
  }

  clearPendingTimers()
  const activeWriter = writer
  const currentEditor = editor.value
  const current = JSON.stringify(currentEditor)
  if (isAutoSave && current === confirmed.value) {
    dirty.value = false
    status.value = 'Entwurf gespeichert'
    return
  }

  const sequence = ++generation
  busy.value = create
  saving.value = true
  status.value = 'Speichern …'
  error.value = ''

  const task = (async () => {
    try {
      const run = await activeWriter(currentEditor, create ? options.value : undefined)
      if (request.signal.aborted || epoch !== hydrationEpoch) return
      confirmed.value = current
      const stillDirty = !!editor.value && JSON.stringify(editor.value) !== current
      dirty.value = stillDirty
      if (sequence === generation) {
        status.value = stillDirty ? 'Ungespeicherte Änderungen' : 'Entwurf gespeichert'
      }
      if (run) {
        dirty.value = false
        busy.value = saving.value = false
        emit('openCourse', run)
        return
      }
      if (stillDirty && !conflict.value) {
        scheduleAutoSave(epoch)
      }
    } catch (reason) {
      if (request.signal.aborted || epoch !== hydrationEpoch) return
      conflict.value = !!reason && typeof reason === 'object' && 'code' in reason && reason.code === '40001'
      if (sequence === generation) {
        error.value = conflict.value
          ? 'Dieser Entwurf wurde inzwischen geändert. Bitte den aktuellen Stand laden.'
          : reason instanceof z.ZodError ||
              (reason instanceof Error &&
                ['invalid_time', 'zone', 'template', 'organisation', 'preset'].includes(reason.message))
            ? 'Bitte Auswahl, Zeitzone, Termine und Pflichtfelder prüfen. Termine dürfen sich nicht überschneiden.'
            : 'Keine Bestätigung erhalten. Erneut versuchen oder gespeicherten Stand prüfen.'
        status.value = ''
      }
    } finally {
      if (!request.signal.aborted && epoch === hydrationEpoch && sequence === generation) {
        busy.value = saving.value = false
      }
    }
  })()

  inFlightWrite = task
  try {
    await task
  } finally {
    if (inFlightWrite === task) inFlightWrite = undefined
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
    <UButton v-if="saved?.course_run_id" @click="$emit('openCourse', saved.course_run_id)"
      >Angelegten Kurs öffnen</UButton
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
