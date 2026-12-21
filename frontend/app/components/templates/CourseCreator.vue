<script setup lang="ts">
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { useRoute, useRouter } from '#app'
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import { z } from 'zod'
import { calendarCourseSchedule } from '../../../shared/calendar/course-calendar-link'
import { usePortal } from '~/composables/usePortal'
import CoursePresetPicker from './CoursePresetPicker.vue'
import { adoptTime, type Adoption } from '~/lib/course-presets'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { Installation } from '~/lib/installation'
import {
  choices,
  draftWriter,
  drafts,
  freshSnapshot,
  manageDraft,
  type CreatorContext,
  type CreatorOptions,
  type CreatorSnapshot,
  type Draft,
} from '~/lib/course-creator'
import { mayPlan } from '~/lib/course-planning'
import type { Options } from '~/lib/academy-courses'
import Button from '~/components/ui/Button.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import CourseCreatorForm from '~/components/organisms/CourseCreatorForm.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ flags: Installation; initialOptions?: Options }>()
const emit = defineEmits<{ created: [] }>()
const route = useRoute(),
  router = useRouter()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const key = computed(() => z.uuid().safeParse(route.query.creator).data)
const library = ref(false)
const open = computed(() => library.value || route.query.creator !== undefined)
const editor = ref<CreatorSnapshot>()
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
const saved = shallowRef<Draft>()
const entries = shallowRef<Draft[]>([])
const options = shallowRef<CreatorOptions>()
const stage = ref<'ready' | 'loading' | 'unavailable' | 'denied'>('loading')
const status = ref('')
const error = ref('')
const busy = ref(false)
const saving = ref(false)
const conflict = ref(false)
const retry = ref(0)
const discard = ref('')
const confirmed = ref('')
const dirty = computed(() => !!editor.value && JSON.stringify(editor.value) !== confirmed.value)
let ctx: CreatorContext | undefined
let writer: ReturnType<typeof draftWriter> | undefined
let timer: ReturnType<typeof setTimeout> | undefined
let copy: { id: string; source: string } | undefined
let generation = 0
watch(
  [
    open,
    key,
    () => session.value?.access_token,
    () => permissions.value.join(','),
    () => props.flags.writable,
    retry,
  ],
  (_, __, cleanup) => {
    const control = new AbortController()
    cleanup(() => {
      control.abort()
      clearTimeout(timer)
    })
    clearTimeout(timer)
    editor.value = undefined
    writer = saved.value = ctx = options.value = undefined
    error.value = confirmed.value = status.value = discard.value = ''
    busy.value = saving.value = conflict.value = false
    stage.value = 'loading'
    entries.value = []
    if (!open.value) return
    if (route.query.creator === 'new') {
      void router.replace({ query: { ...route.query, creator: crypto.randomUUID(), startCreator: '1' } })
      return
    }
    if (
      !client ||
      !session.value ||
      !props.flags.writable ||
      (!props.flags.academy && !mayPlan(permissions.value)) ||
      (!key.value && route.query.creator !== undefined)
    ) {
      stage.value = 'denied'
      return
    }
    const request: CreatorContext = {
      client,
      session: session.value,
      permissions: permissions.value,
      signal: control.signal,
      flags: props.flags,
    }
    ctx = request
    const id = key.value
    const fresh = route.query.startCreator === '1'
    void drafts(request, id)
      .then(async (rows) => {
        if (control.signal.aborted) return
        if (!id) entries.value = rows
        else {
          const row = rows[0]
          if ((!row && !fresh) || row?.state === 'discarded' || (row?.state === 'editing' && !row.payload))
            throw new Error('denied')
          saved.value = row
          if (row?.state !== 'created') {
            const selection = props.initialOptions ?? (await choices(request))
            if (control.signal.aborted) return
            options.value = selection
            writer = draftWriter(request, id, row)
            const data = row?.payload ? structuredClone(row.payload) : freshSnapshot()
            if (fresh && !row) {
              const minute = (value: unknown) => (typeof value === 'string' ? value : null)
              const schedule = calendarCourseSchedule(
                minute(route.query.planFrom),
                minute(route.query.planUntil),
                minute(route.query.planZone),
              )
              if (schedule) {
                data.run.time_zone = schedule.time_zone
                data.run.sessions = [{ starts_at: schedule.starts_at, ends_at: schedule.ends_at }]
              }
            }
            confirmed.value = JSON.stringify(data)
            editor.value = data
            status.value = row ? 'Gespeicherter Entwurf' : 'Noch nicht gespeichert'
          }
        }
        stage.value = 'ready'
      })
      .catch((reason) => {
        if (!control.signal.aborted)
          stage.value = reason.message === 'denied' || reason.code === '42501' ? 'denied' : 'unavailable'
      })
  },
  { immediate: true, flush: 'sync' },
)
function leaving() {
  return (
    !busy.value && !saving.value && (!dirty.value || window.confirm('Ungespeicherte Änderungen verwerfen?'))
  )
}
onBeforeRouteLeave(leaving)
onBeforeRouteUpdate((to, from) => to.query.creator === from.query.creator || leaving())
function beforeUnload(event: BeforeUnloadEvent) {
  if (!dirty.value && !busy.value && !saving.value) return
  event.preventDefault()
  event.returnValue = true
}
window.addEventListener('beforeunload', beforeUnload)
onScopeDispose(() => window.removeEventListener('beforeunload', beforeUnload))
function navigate(id?: string, fresh = false) {
  if (busy.value || saving.value) return
  if (!key.value && !id && route.query.creator === undefined) {
    library.value = false
    return
  }
  void router
    .replace({
      query: {
        ...route.query,
        creator: id,
        startCreator: fresh ? '1' : undefined,
        planFrom: undefined,
        planUntil: undefined,
        planZone: undefined,
      },
    })
    .then((failure) => {
      if (!failure) library.value = false
    })
}
function start() {
  navigate(crypto.randomUUID(), true)
}
function showCourse(run: string) {
  library.value = false
  void router.replace({
    path: props.flags.academy ? '/lms' : '/courses',
    query: { run, ...(!props.flags.academy && { view: 'course' }) },
  })
  emit('created')
}
watch(
  editor,
  () => {
    clearTimeout(timer)
    if (!dirty.value || conflict.value) return
    status.value = 'Ungespeicherte Änderungen'
    timer = setTimeout(() => void write(false), 950)
  },
  { deep: true },
)
async function write(create: boolean) {
  const request = ctx
  if (!request || !editor.value || !writer || busy.value || conflict.value) return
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
    status.value = dirty.value ? 'Ungespeicherte Änderungen' : 'Entwurf gespeichert'
    if (run) {
      busy.value = saving.value = false
      showCourse(run)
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
  const request = ctx
  if (!request || busy.value || !options.value) return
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
async function manage(row: Draft, duplicate: boolean) {
  const request = ctx
  if (!request || busy.value) return
  busy.value = true
  error.value = ''
  if (duplicate && copy?.source !== row.id) copy = { id: crypto.randomUUID(), source: row.id }
  try {
    const updated = await manageDraft(request, row, duplicate ? copy?.id : undefined)
    if (request.signal.aborted) return
    busy.value = false
    if (duplicate) {
      copy = undefined
      navigate(updated.id)
    } else retry.value++
  } catch {
    if (!request.signal.aborted) error.value = 'Änderung nicht bestätigt. Bitte gespeicherten Stand prüfen.'
  } finally {
    if (!request.signal.aborted) busy.value = false
  }
}
function reload() {
  if (leaving()) retry.value++
}
</script>
<template>
  <Button variant="outline" @click="library = true">Kursentwürfe</Button>
  <PanelDrawer
    :open="open"
    :title="key ? 'Kurs erstellen' : 'Meine Kursentwürfe'"
    description="Persönliche Entwürfe und angelegte Kurse"
    @update:open="!$event && navigate()"
  >
    <AsyncState v-if="stage !== 'ready'" :state="stage" @retry="reload" />
    <Button v-else-if="saved?.course_run_id" @click="showCourse(saved.course_run_id)"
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
    <div v-else class="grid gap-4 text-sm">
      <Button :disabled="busy" @click="start">Neuen Kurs erstellen</Button>
      <p v-if="!entries.length" class="text-muted-foreground">Keine gespeicherten Entwürfe.</p>
      <article v-for="row in entries" :key="row.id" class="grid gap-2 border-t pt-3">
        <h3 class="wrap-anywhere font-semibold">{{ row.title || 'Ohne Titel' }}</h3>
        <p class="text-muted-foreground">
          {{ row.from_enquiry ? 'Anfrage · ' : '' }}{{ new Date(row.updated_at).toLocaleString('de-DE') }}
        </p>
        <div class="flex flex-wrap gap-2">
          <Button v-if="row.course_run_id" size="sm" :disabled="busy" @click="showCourse(row.course_run_id)"
            >Kurs öffnen</Button
          >
          <template v-else-if="row.state === 'editing'">
            <Button size="sm" :disabled="busy" @click="navigate(row.id)">Fortsetzen</Button>
            <Button
              v-if="!row.from_enquiry"
              size="sm"
              variant="outline"
              :disabled="busy"
              @click="manage(row, true)"
              >Duplizieren</Button
            >
            <Button size="sm" variant="ghost" :disabled="busy" @click="discard = row.id">Verwerfen</Button>
          </template>
        </div>
        <div v-if="discard === row.id" class="grid gap-2">
          <p>Diesen Entwurf dauerhaft verwerfen?</p>
          <Button variant="destructive" :disabled="busy" @click="manage(row, false)"
            >Endgültig verwerfen</Button
          >
          <Button variant="outline" :disabled="busy" @click="discard = ''">Abbrechen</Button>
        </div>
      </article>
    </div>
    <div v-if="error" role="alert" class="mt-4 grid gap-2 text-sm text-danger">
      {{ error }}<Button variant="outline" @click="reload">Stand laden</Button>
    </div>
  </PanelDrawer>
</template>
