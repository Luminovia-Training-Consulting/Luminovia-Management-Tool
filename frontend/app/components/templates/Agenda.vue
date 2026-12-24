<script setup lang="ts">
import { ref, shallowRef, computed, defineAsyncComponent, onMounted, onUnmounted, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import { CalendarClock, Download } from 'lucide-vue-next'
import { z } from 'zod'
import { DateTime } from 'luxon'
import { getDateTimeFormatter } from '~/lib/format-cache'
import {
  cachedRead,
  invalidateDomainCache,
  invalidateQueryCacheForUser,
  peekCached,
  scopedCacheKey,
  swrRead,
} from '~/lib/query-cache'
import { agendaRange } from '~/lib/agenda-tools'
import { globalEventCalendarFile, calendarFile } from '../../../shared/calendar/ical'
import { saveBlob } from '~/lib/document-download'
import {
  appointmentDraft,
  appointmentFailure,
  appointmentOperation,
  meetingHref,
  saveAppointment,
} from '~/lib/agenda-command'
import { calendarCourseHref } from '../../../shared/calendar/course-calendar-link'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  calendarDate,
  dayKey,
  deduplicateAgendaRows,
  filterAgenda,
  localDay,
  windowRows,
  assignmentRows,
  courseRows,
  eventRows,
  type Appointment,
} from '~/lib/agenda'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import DateToolbar from '~/components/molecules/DateToolbar.vue'
import AgendaSearchBar, { type AgendaCategoryFilter } from '~/components/molecules/AgendaSearchBar.vue'
import AgendaCompactHeader from '~/components/molecules/AgendaCompactHeader.vue'
import AgendaResults from '~/components/organisms/AgendaResults.vue'
import AgendaDetailPanel from '~/components/organisms/AgendaDetailPanel.vue'
import { monthDays, monthlyAppointments, readColors, type Palette } from '~/lib/agenda-display'

const AppointmentEditor = defineAsyncComponent(() => import('~/components/templates/AppointmentEditor.vue'))
const AgendaTools = defineAsyncComponent(() => import('./AgendaTools.vue'))
const AgendaAvailability = defineAsyncComponent(() => import('./AgendaAvailability.vue'))

const COLOR_PREFS_TTL_MS = 5 * 60_000

const props = defineProps<{ compact?: boolean }>()
const availabilityOpen = ref(false)
const client = usePortal()
const { session, authenticated, permissions } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const today = dayKey(new Date())
const desktopQuery = typeof window === 'undefined' ? undefined : window.matchMedia('(min-width: 80rem)')
const isDesktop = ref(Boolean(desktopQuery?.matches))
let actionController: AbortController | undefined
function onViewportResize() {
  isDesktop.value = Boolean(desktopQuery?.matches)
}
function isInteractiveTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false
  return Boolean(
    target.closest(
      'input, textarea, select, [contenteditable="true"], [role="dialog"], [role="textbox"], [role="combobox"], [role="menu"], [role="listbox"]',
    ),
  )
}
function onCalendarKeydown(event: KeyboardEvent) {
  if (props.compact || editor.value || availabilityOpen.value) return
  if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return
  if (isInteractiveTarget(event.target)) return
  if (event.key === 'ArrowLeft') {
    event.preventDefault()
    move(-1)
  } else if (event.key === 'ArrowRight') {
    event.preventDefault()
    move(1)
  } else if (event.key === 't' || event.key === 'T') {
    event.preventDefault()
    move(0)
  }
}
onMounted(() => {
  onViewportResize()
  desktopQuery?.addEventListener('change', onViewportResize)
  window.addEventListener('keydown', onCalendarKeydown)
})
onUnmounted(() => {
  desktopQuery?.removeEventListener('change', onViewportResize)
  window.removeEventListener('keydown', onCalendarKeydown)
  actionController?.abort()
})
const day = computed(() =>
  !props.compact && calendarDate(route.query.day) ? String(route.query.day) : today,
)
const first = computed(() => calendarDate(day.value)!)
const zone = ref(Intl.DateTimeFormat().resolvedOptions().timeZone)
const createCourse = computed(() =>
  calendarCourseHref({
    starts_at: day.value + 'T09:00',
    ends_at: day.value + 'T17:00',
    time_zone: zone.value,
  }),
)
const monthly = computed(() => !props.compact && route.query.view !== 'week')
const month = computed(() => (monthly.value ? day.value.slice(0, 7) : ''))
const days = computed(() => (month.value ? monthDays(month.value) : []))
const weekDays = computed(() =>
  props.compact ? [] : Array.from({ length: 7 }, (_, i) => dayKey(localDay(first.value, i))),
)
const range = computed(() =>
  monthly.value
    ? agendaRange(days.value[0]!, days.value.at(-1)!, zone.value)
    : agendaRange(day.value, dayKey(localDay(first.value, 6)), zone.value),
)
const palette = shallowRef<Palette>()
watch(
  [() => (authenticated.value ? session.value?.user.id : undefined), () => props.compact],
  ([actor, isCompact], _, cleanup) => {
    if (!actor || !client || !session.value || isCompact) {
      palette.value = undefined
      return
    }
    const controller = new AbortController()
    cleanup(() => controller.abort())
    const key = scopedCacheKey(actor, 'agenda-colors')
    const cached = peekCached<Palette>(key)
    if (cached !== undefined) palette.value = cached
    void swrRead(
      key,
      COLOR_PREFS_TTL_MS,
      (signal) => {
        const latest = session.value
        if (!latest || latest.user.id !== actor) return Promise.reject(new Error('denied'))
        return readColors({ client, session: latest, signal })
      },
      (fresh) => {
        if (!controller.signal.aborted) palette.value = fresh
      },
    )
      .then((result) => {
        if (!controller.signal.aborted) palette.value = result
      })
      .catch(() => {
        // Optional colour preference falls back to default tones.
      })
  },
  { immediate: true },
)
function onColorsSaved(next: Palette) {
  palette.value = next
  const actor = session.value?.user.id
  if (actor) invalidateQueryCacheForUser(actor, 'agenda-colors')
}
function toggleView() {
  void router.replace({
    query: { ...route.query, day: day.value, view: monthly.value ? 'week' : undefined },
  })
}
const shared = computed(() => !props.compact && route.query.scope === 'courses')
const run = computed(() => (shared.value ? z.uuid().safeParse(route.query.run).data : undefined))
const pendingDay = ref('')
watch(
  () => route.query.day,
  () => {
    pendingDay.value = ''
  },
)
const activeDay = computed(() =>
  !props.compact && calendarDate(pendingDay.value) ? pendingDay.value : day.value,
)
const activeDate = computed(() => calendarDate(activeDay.value) ?? first.value)
function navigate(value: string, courses = shared.value, focus = run.value) {
  if (!calendarDate(value) || props.compact) return
  pendingDay.value = value
  void router.replace({
    query: { ...route.query, day: value, scope: courses ? 'courses' : undefined, run: focus || undefined },
  })
}
const search = ref('')
const categoryFilter = ref<AgendaCategoryFilter>('all')
const editor = shallowRef<{ item?: Appointment }>()
const saved = ref(false)
const actionBusy = ref(false)
const actionError = ref('')
function edit(item?: Appointment) {
  selected.value = undefined
  editor.value = { item }
  saved.value = false
  actionError.value = ''
}
function completed(date: string) {
  invalidateDomainCache('agenda', 'dashboard')
  editor.value = undefined
  saved.value = true
  actionError.value = ''
  search.value = ''
  if (shared.value || (date && date !== day.value)) navigate(date || day.value, false, '')
  refresh.value++
}
function toolsChanged() {
  invalidateDomainCache('agenda', 'dashboard')
  refresh.value++
}
const message = ref<string>()
const selected = shallowRef<Appointment>()
const meeting = computed(() => meetingHref(selected.value?.personal?.meeting ?? ''))
const items = shallowRef<Appointment[]>([])
function matchesCategory(row: Appointment, category: AgendaCategoryFilter) {
  if (category === 'all') return true
  if (category === 'personal') return Boolean(row.personal)
  if (category === 'assignment') return Boolean(row.job)
  if (category === 'course') return Boolean(row.run && !row.job)
  return Boolean(row.published)
}
const visible = computed(() =>
  deduplicateAgendaRows(
    filterAgenda(items.value, search.value, run.value).filter((row) =>
      matchesCategory(row, categoryFilter.value),
    ),
  ),
)
const monthRows = computed(() => monthlyAppointments(days.value, zone.value, visible.value))
const weekRows = computed(() =>
  monthly.value ? undefined : monthlyAppointments(weekDays.value, zone.value, visible.value),
)
function open(item: Appointment, clickedDay?: string) {
  selected.value = item
  const fallbackKey =
    DateTime.fromISO(item.start, { zone: zone.value }).toISODate() ?? dayKey(new Date(item.start))
  const key = clickedDay && calendarDate(clickedDay) ? clickedDay : fallbackKey
  if (monthly.value && key !== activeDay.value && calendarDate(key)) navigate(key)
}
function selectDay(key: string) {
  selected.value = undefined
  navigate(key)
  const only = monthRows.value.get(key)
  if (only?.length === 1) selected.value = only[0]
}
watch([activeDay, visible], () => {
  const current = selected.value
  if (!current) return
  const present = visible.value.some((row) => row.id === current.id && !!row.job === !!current.job)
  const sameDay =
    !monthly.value ||
    Boolean(
      monthRows.value
        .get(activeDay.value)
        ?.some((row) => row.id === current.id && !!row.job === !!current.job),
    )
  if (!present || !sameDay) selected.value = undefined
})
const hasMonthRows = computed(() => {
  for (const list of monthRows.value.values()) if (list.length) return true
  return false
})
const selectedDayItems = computed(() => (monthly.value ? (monthRows.value.get(activeDay.value) ?? []) : []))
const dayPanelOpen = computed(() => monthly.value && isDesktop.value && !props.compact)
const dayLabelFormatter = getDateTimeFormatter('de-DE', {
  weekday: 'long',
  day: 'numeric',
  month: 'long',
  year: 'numeric',
})
const selectedDayLabel = computed(() => dayLabelFormatter.format(activeDate.value))
const display = computed(() => {
  if (!monthly.value) return visible.value
  const dayItems = selectedDayItems.value
  if (dayItems.length || hasMonthRows.value) return dayItems
  return visible.value
})
const status = ref<'loading' | 'unavailable' | 'denied' | 'empty'>()
const refresh = ref(0)
let lastRefresh = 0
const date = getDateTimeFormatter('de-DE', { day: 'numeric', month: 'short', year: 'numeric' })
const full = computed(() =>
  getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeStyle: 'short', timeZone: zone.value }),
)
const selectedRange = computed(() =>
  selected.value
    ? `${full.value.format(new Date(selected.value.start))} – ${full.value.format(new Date(selected.value.end))}`
    : '',
)
function saveEvent(target?: Appointment) {
  const item = target ?? selected.value
  if (!item) return
  if (item.event) {
    saveBlob(
      new Blob([globalEventCalendarFile(item.event, 'Veranstaltung')], {
        type: 'text/calendar;charset=utf-8',
      }),
      'veranstaltung.ics',
    )
    return
  }
  const rawId = item.id.replace(/^course-/, '')
  const safeId = z.uuid().safeParse(rawId).success ? rawId : crypto.randomUUID()
  const safeZone = zone.value || Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
  const ics = calendarFile(
    [
      {
        id: safeId,
        kind: item.personal ? 'private' : 'assignment',
        title: item.title || 'Termin',
        starts_at: item.start,
        ends_at: item.end,
        time_zone: safeZone,
      },
    ],
    item.title || 'Termin',
  )
  const fileName = item.run ? 'kurs.ics' : item.job ? 'auftrag.ics' : 'termin.ics'
  saveBlob(new Blob([ics], { type: 'text/calendar;charset=utf-8' }), fileName)
}
function exportVisibleIcs() {
  const safeZone = zone.value || Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
  const valid = visible.value
    .filter((item) => Date.parse(item.end) > Date.parse(item.start))
    .map((item) => {
      const rawId = item.id.replace(/^course-/, '')
      const safeId = z.uuid().safeParse(rawId).success ? rawId : crypto.randomUUID()
      return {
        id: safeId,
        kind: (item.personal ? 'private' : 'assignment') as 'private' | 'assignment',
        title: item.title || 'Termin',
        starts_at: item.start,
        ends_at: item.end,
        time_zone: item.event?.time_zone || safeZone,
      }
    })
  if (!valid.length) return
  const ics = calendarFile(valid, shared.value ? 'Kurse & Veranstaltungen' : 'Meine Termine')
  const fileName = shared.value ? 'kalender-kurse.ics' : 'kalender-termine.ics'
  saveBlob(new Blob([ics], { type: 'text/calendar;charset=utf-8' }), fileName)
}
async function runPersonalAction(item: Appointment, mode: 'delete' | 'duplicate') {
  const current = session.value
  if (!client || !current || !item.personal?.version || actionBusy.value) return
  actionController?.abort()
  const controller = new AbortController()
  actionController = controller
  actionBusy.value = true
  actionError.value = ''
  saved.value = false
  try {
    const draft = appointmentDraft(activeDate.value, item)
    const operation =
      mode === 'delete'
        ? appointmentOperation(current.user.id, draft, item, true)
        : appointmentOperation(current.user.id, {
            ...draft,
            title: `${item.title} (Kopie)`.slice(0, 200),
          })
    await saveAppointment(client, current, operation, crypto.randomUUID(), controller.signal)
    if (controller.signal.aborted) return
    invalidateDomainCache('agenda', 'dashboard')
    selected.value = undefined
    saved.value = true
    refresh.value++
  } catch (err) {
    if (!controller.signal.aborted) actionError.value = appointmentFailure(err)
  } finally {
    if (actionController === controller) {
      actionController = undefined
      actionBusy.value = false
    }
  }
}
const label = computed(() =>
  monthly.value
    ? first.value.toLocaleDateString('de-DE', { month: 'long', year: 'numeric' })
    : date.formatRange(first.value, localDay(first.value, 6)),
)
function move(n: number) {
  if (monthly.value && n) {
    navigate(DateTime.fromISO(day.value, { zone: 'UTC' }).plus({ months: n }).toISODate()!)
    return
  }
  navigate(dayKey(n ? localDay(first.value, 7 * n) : new Date()))
}
watch([range, shared, () => session.value?.user.id], ([, nextShared, nextUser], prev) => {
  search.value = ''
  editor.value = undefined
  actionError.value = ''
  if (prev && (nextShared !== prev[1] || nextUser !== prev[2])) categoryFilter.value = 'all'
  if (prev && nextUser !== prev[2]) saved.value = false
})
watch(
  [range, () => (authenticated.value ? session.value?.user.id : undefined), shared, refresh],
  async ([{ start: from, end: to }, actor, courses, currentRefresh], prev, cleanup) => {
    const force = currentRefresh > 0 && currentRefresh !== lastRefresh
    const isRefreshOnly =
      force &&
      prev !== undefined &&
      prev[0]?.start.getTime() === from.getTime() &&
      prev[0]?.end.getTime() === to.getTime() &&
      prev[1] === actor &&
      prev[2] === courses &&
      items.value.length > 0
    lastRefresh = currentRefresh
    message.value = undefined
    if (!isRefreshOnly) {
      selected.value = undefined
      items.value = []
    }
    if (!actor || !client) {
      items.value = []
      selected.value = undefined
      status.value = 'denied'
      return
    }
    const controller = new AbortController()
    cleanup(() => controller.abort())
    status.value = 'loading'
    const { signal } = controller
    const scope = courses ? 'courses' : 'personal'
    const fromIso = from.toISOString()
    const toIso = to.toISOString()
    const sources: Array<{ name: string; load: (sharedSignal: AbortSignal) => Promise<Appointment[]> }> =
      courses
        ? [
            { name: 'courses', load: (s) => courseRows(client, from, to, s) },
            { name: 'events', load: (s) => eventRows(client, from, to, s) },
          ]
        : [
            { name: 'personal', load: (s) => windowRows(client, actor, 'personal', from, to, s) },
            { name: 'assignments', load: (s) => assignmentRows(client, actor, from, to, s) },
          ]
    const nextRows: Appointment[] = []
    // Show one source while the other is still loading on cold loads; swap atomically on SWR refresh.
    const results = await Promise.allSettled(
      sources.map(async (source) => {
        const key = `agenda-src:${scope}:${source.name}:${fromIso}:${toIso}`
        const batch = await cachedRead({ userId: actor, key, ttlMs: 30_000, force, signal }, source.load)
        if (!signal.aborted && batch.length) {
          if (isRefreshOnly) {
            nextRows.push(...batch)
          } else {
            items.value = items.value.concat(batch).sort((a, b) => Date.parse(a.start) - Date.parse(b.start))
          }
        }
      }),
    )
    if (signal.aborted) return
    const failures = results.filter((r) => r.status === 'rejected')
    if (isRefreshOnly && failures.length < results.length) {
      items.value = nextRows.sort((a, b) => Date.parse(a.start) - Date.parse(b.start))
    } else if (isRefreshOnly && failures.every((r) => r.reason?.code === '42501')) {
      items.value = []
      selected.value = undefined
    }
    if (failures.length) {
      status.value = failures.every((r) => r.reason?.code === '42501') ? 'denied' : 'unavailable'
      if (failures.length === 1) {
        const names = courses ? ['Kurstermine', 'Veranstaltungen'] : ['Persönliche Termine', 'Aufträge']
        const name = names[results[0]?.status === 'rejected' ? 0 : 1]
        message.value =
          status.value === 'denied'
            ? 'Kein Zugriff auf ' + name + '.'
            : name + ' konnten nicht geladen werden.'
      }
    } else {
      status.value = items.value.length ? undefined : 'empty'
      if (!items.value.length)
        message.value = courses
          ? 'Keine Kurstermine oder Veranstaltungen in diesem Zeitraum.'
          : 'Keine persönlichen Termine oder bestätigten Aufträge in diesem Zeitraum.'
    }
  },
  { immediate: true },
)
</script>
<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-5">
      <AgendaCompactHeader v-if="props.compact" :label="label" />
      <div
        v-else
        class="grid min-w-0 gap-4 rounded-3xl border border-hairline bg-linear-to-br from-calendar/15 via-card to-calendar-lilac/10 p-4 shadow-xs sm:p-5"
      >
        <DateToolbar
          :shared="shared"
          :day="day"
          :label="label"
          :monthly="monthly"
          @toggle="toggleView"
          @move="move"
          @jump="navigate"
          @update:shared="navigate(day, $event, '')"
          @create="edit()"
        />
        <AgendaSearchBar
          v-model:search="search"
          v-model:category="categoryFilter"
          :monthly="monthly"
          :shared="shared"
          :loading="status === 'loading'"
          :has-run-filter="!!run"
          :can-plan-course="shared && permissions.includes('courses.manage')"
          :create-course-href="createCourse"
          @refresh="refresh++"
          @clear-run="navigate(day, true, '')"
        >
          <Button
            variant="outline"
            shape="pill"
            class="shrink-0"
            :disabled="!visible.length"
            @click="exportVisibleIcs"
          >
            <Download class="size-4" aria-hidden="true" />
            .ics exportieren
          </Button>
          <Button variant="outline" shape="pill" class="shrink-0" @click="availabilityOpen = true">
            <CalendarClock class="size-4" aria-hidden="true" />
            Verfügbarkeit &amp; Team
          </Button>
          <AgendaTools
            :key="session?.user.id"
            v-model:zone="zone"
            :day="day"
            :from="range.start"
            :to="range.end"
            @colors="onColorsSaved"
            @changed="toolsChanged"
          />
        </AgendaSearchBar>
        <p class="text-xs text-muted-foreground">Zeitzone · {{ zone }} · Kürzel: ←/→ Zeitraum, T Heute</p>
        <Alert v-if="saved" tone="success">Kalender aktualisiert.</Alert>
        <Alert v-if="actionError" tone="destructive" role="alert">{{ actionError }}</Alert>
      </div>
      <AgendaResults
        :status="status"
        :message="message"
        :monthly="monthly"
        :compact="props.compact"
        :hide-list="dayPanelOpen"
        :day="activeDay"
        :days="days"
        :week-days="weekDays"
        :zone="zone"
        :palette="palette"
        :month-rows="monthRows"
        :week-rows="weekRows"
        :items="items"
        :display="display"
        :selected="selected"
        @retry="refresh++"
        @navigate="selectDay"
        @select="selected = $event"
        @open="open"
      />
    </section>
    <AgendaDetailPanel
      :selected="selected"
      :day-items="display"
      :day-label="selectedDayLabel"
      :day-panel-open="dayPanelOpen"
      :zone="zone"
      :palette="palette"
      :range-label="selectedRange"
      :meeting="meeting"
      :compact="compact"
      :busy="actionBusy"
      @close="selected = undefined"
      @select="selected = $event"
      @save-event="saveEvent"
      @edit="edit"
      @duplicate="runPersonalAction($event, 'duplicate')"
      @remove="runPersonalAction($event, 'delete')"
    />
    <AppointmentEditor
      v-if="editor"
      :day="activeDate"
      :item="editor.item"
      @close="editor = undefined"
      @saved="completed"
    />
    <Dialog
      v-if="!props.compact"
      v-model:open="availabilityOpen"
      class="max-h-[92dvh] w-[min(64rem,calc(100%-2rem))]"
      title="Verfügbarkeit & Team"
      description="Eigene Verfügbarkeiten pflegen und freigegebene Team-Kapazitäten einsehen."
    >
      <AgendaAvailability
        v-if="availabilityOpen"
        :from="range.start"
        :to="range.end"
        :zone="zone"
        @changed="toolsChanged"
      />
    </Dialog>
  </div>
</template>
