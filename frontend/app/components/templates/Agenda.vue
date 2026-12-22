<script setup lang="ts">
import { ref, shallowRef, computed, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import { z } from 'zod'
import { DateTime } from 'luxon'
import AppointmentEditor from '~/components/templates/AppointmentEditor.vue'
import AgendaTools from './AgendaTools.vue'
import { agendaRange } from '~/lib/agenda-tools'
import { globalEventCalendarFile } from '../../../shared/calendar/ical'
import { saveBlob } from '~/lib/document-download'
import { meetingHref } from '~/lib/agenda-command'
import { calendarCourseHref } from '../../../shared/calendar/course-calendar-link'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  calendarDate,
  dayKey,
  filterAgenda,
  localDay,
  windowRows,
  assignmentRows,
  courseRows,
  eventRows,
  type Appointment,
} from '~/lib/agenda'
import Alert from '~/components/ui/Alert.vue'
import DateToolbar from '~/components/molecules/DateToolbar.vue'
import AgendaSearchBar from '~/components/molecules/AgendaSearchBar.vue'
import AgendaCompactHeader from '~/components/molecules/AgendaCompactHeader.vue'
import AgendaResults from '~/components/organisms/AgendaResults.vue'
import AgendaDetailPanel from '~/components/organisms/AgendaDetailPanel.vue'
import { monthDays, monthlyAppointments, readColors } from '~/lib/agenda-display'
import { useCourseQuery } from '~/composables/useCourseQuery'

const props = defineProps<{ compact?: boolean }>()
const client = usePortal()
const { session, authenticated, permissions } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const today = dayKey(new Date())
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
const { value: palette } = useCourseQuery(() => (props.compact ? '' : 'colors'), readColors)
function toggleView() {
  void router.replace({
    query: { ...route.query, day: day.value, view: monthly.value ? 'week' : undefined },
  })
}
const shared = computed(() => !props.compact && route.query.scope === 'courses')
const run = computed(() => (shared.value ? z.uuid().safeParse(route.query.run).data : undefined))
function navigate(value: string, courses = shared.value, focus = run.value) {
  if (!calendarDate(value) || props.compact) return
  void router.replace({
    query: { ...route.query, day: value, scope: courses ? 'courses' : undefined, run: focus || undefined },
  })
}
const search = ref('')
const editor = shallowRef<{ item?: Appointment }>()
const saved = ref(false)
function edit(item?: Appointment) {
  selected.value = undefined
  editor.value = { item }
  saved.value = false
}
function completed(date: string) {
  editor.value = undefined
  saved.value = true
  search.value = ''
  if (date && date !== day.value) navigate(date, false, '')
  else refresh.value++
}
const message = ref<string>()
const selected = ref<Appointment>()
const meeting = computed(() => meetingHref(selected.value?.personal?.meeting ?? ''))
const items = shallowRef<Appointment[]>([])
const visible = computed(() => filterAgenda(items.value, search.value, run.value))
const monthRows = computed(() => monthlyAppointments(days.value, zone.value, visible.value))
const weekRows = computed(() =>
  monthly.value ? undefined : monthlyAppointments(weekDays.value, zone.value, visible.value),
)
function open(item: Appointment) {
  if (item.run && !item.job) void router.push({ path: '/courses', query: { run: item.run, view: 'course' } })
  else selected.value = item
}
const hasMonthRows = computed(() => {
  for (const list of monthRows.value.values()) if (list.length) return true
  return false
})
const display = computed(() => {
  if (!monthly.value) return visible.value
  const dayItems = monthRows.value.get(day.value) ?? []
  if (dayItems.length || hasMonthRows.value) return dayItems
  return visible.value
})
const status = ref<'loading' | 'unavailable' | 'denied' | 'empty'>()
const refresh = ref(0)
const date = new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'short', year: 'numeric' })
const full = computed(
  () => new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short', timeZone: zone.value }),
)
const selectedRange = computed(() =>
  selected.value
    ? `${full.value.format(new Date(selected.value.start))} – ${full.value.format(new Date(selected.value.end))}`
    : '',
)
function saveEvent() {
  const event = selected.value?.event
  if (event)
    saveBlob(
      new Blob([globalEventCalendarFile(event, 'Veranstaltung')], { type: 'text/calendar;charset=utf-8' }),
      'veranstaltung.ics',
    )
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
watch([range, shared, () => session.value?.user.id], () => {
  search.value = ''
  editor.value = undefined
  saved.value = false
})
watch(
  [range, () => (authenticated.value ? session.value?.user.id : undefined), shared, refresh],
  async ([{ start: from, end: to }, actor, courses], _, cleanup) => {
    selected.value = undefined
    message.value = undefined
    items.value = []
    if (!actor || !client) {
      status.value = 'denied'
      return
    }
    const controller = new AbortController()
    cleanup(() => controller.abort())
    status.value = 'loading'
    const { signal } = controller
    const sources = courses
      ? [courseRows(client, from, to, signal), eventRows(client, from, to, signal)]
      : [
          windowRows(client, actor, 'personal', from, to, signal),
          assignmentRows(client, actor, from, to, signal),
        ]
    // Show one source while the other is still loading. Never append an obsolete week.
    const results = await Promise.allSettled(
      sources.map(async (source) => {
        const batch = await source
        if (!signal.aborted && batch.length) {
          items.value = items.value.concat(batch).sort((a, b) => Date.parse(a.start) - Date.parse(b.start))
        }
      }),
    )
    if (signal.aborted) return
    const failures = results.filter((r) => r.status === 'rejected')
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
          :monthly="monthly"
          :shared="shared"
          :loading="status === 'loading'"
          :has-run-filter="!!run"
          :can-plan-course="shared && permissions.includes('courses.manage')"
          :create-course-href="createCourse"
          @refresh="refresh++"
          @clear-run="navigate(day, true, '')"
        >
          <AgendaTools
            :key="session?.user.id"
            v-model:zone="zone"
            :day="day"
            :from="range.start"
            :to="range.end"
            @colors="palette = $event"
            @changed="refresh++"
          />
        </AgendaSearchBar>
        <p class="text-xs text-muted-foreground">Zeitzone · {{ zone }}</p>
        <Alert v-if="saved" tone="success">Kalender aktualisiert.</Alert>
      </div>
      <AgendaResults
        :status="status"
        :message="message"
        :monthly="monthly"
        :compact="props.compact"
        :day="day"
        :days="days"
        :week-days="weekDays"
        :zone="zone"
        :palette="palette"
        :month-rows="monthRows"
        :week-rows="weekRows"
        :items="items"
        :display="display"
        @retry="refresh++"
        @navigate="navigate($event)"
        @select="selected = $event"
        @open="open"
      />
    </section>
    <AgendaDetailPanel
      :selected="selected"
      :range-label="selectedRange"
      :meeting="meeting"
      :compact="compact"
      @close="selected = undefined"
      @save-event="saveEvent"
      @edit="edit"
    />
    <AppointmentEditor
      v-if="editor"
      :day="first"
      :item="editor.item"
      @close="editor = undefined"
      @saved="completed"
    />
  </div>
</template>
