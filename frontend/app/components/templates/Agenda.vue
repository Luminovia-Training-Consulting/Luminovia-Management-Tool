<script setup lang="ts">
import { ref, shallowRef, computed, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import { z } from 'zod'
import { RefreshCw, X } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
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
import DateToolbar from '~/components/molecules/DateToolbar.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AgendaList from '~/components/organisms/AgendaList.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import AgendaMonth from '~/components/organisms/AgendaMonth.vue'
import { monthDays, monthlyAppointments, readColors } from '~/lib/agenda-display'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { DateTime } from 'luxon'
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
const monthly = computed(() => !props.compact && route.query.view === 'month')
const month = computed(() => (monthly.value ? day.value.slice(0, 7) : ''))
const days = computed(() => (month.value ? monthDays(month.value) : []))
const range = computed(() =>
  monthly.value
    ? agendaRange(days.value[0]!, days.value.at(-1)!, zone.value)
    : agendaRange(day.value, dayKey(localDay(first.value, 6)), zone.value),
)
const { value: palette } = useCourseQuery(() => (props.compact ? '' : 'colors'), readColors)
function toggleView() {
  void router.replace({
    query: { ...route.query, day: day.value, view: monthly.value ? undefined : 'month' },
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
const display = computed(() => (monthly.value ? (monthRows.value.get(day.value) ?? []) : visible.value))
const status = ref<'loading' | 'unavailable' | 'denied' | 'empty'>()
const refresh = ref(0)
const date = new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'short', year: 'numeric' })
const full = computed(
  () => new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short', timeZone: zone.value }),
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
      <div v-if="props.compact" class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 class="text-xl font-semibold">Die nächsten sieben Tage</h2>
          <p class="mt-1 text-sm text-muted-foreground">{{ label }}</p>
        </div>
        <Button as-child variant="outline"><NuxtLink to="/calendar">Zum Kalender</NuxtLink></Button>
      </div>
      <template v-else>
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
        <div class="flex flex-wrap items-center gap-2">
          <SearchField
            v-model="search"
            class="min-w-0 flex-1"
            :label="monthly ? 'Termine dieses Monats durchsuchen' : 'Termine dieser Woche durchsuchen'"
            :placeholder="shared ? 'Kurs, Thema, Firma oder Lehrkraft suchen' : 'Termin oder Auftrag suchen'"
          />
          <Button
            size="icon"
            variant="outline"
            aria-label="Kalender aktualisieren"
            :disabled="status === 'loading'"
            @click="refresh++"
            ><RefreshCw aria-hidden="true"
          /></Button>
          <Button v-if="run" variant="secondary" @click="navigate(day, true, '')"
            ><X aria-hidden="true" />Kursfilter entfernen</Button
          >
          <Button v-if="shared && permissions.includes('courses.manage')" as-child
            ><NuxtLink :to="createCourse">Kurs planen</NuxtLink></Button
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
        </div>
        <p class="text-xs text-muted-foreground">Zeitzone · {{ zone }}</p>
        <p v-if="saved" role="status" class="text-sm text-success">Kalender aktualisiert.</p>
      </template>
      <p v-if="status === 'loading' && items.length" role="status" class="text-sm text-muted-foreground">
        Weitere Termine werden geladen …
      </p>
      <AsyncState v-else-if="status" :state="status" :message="message" @retry="refresh++" />
      <AgendaMonth
        v-if="monthly"
        :day="day"
        :days="days"
        :palette="palette"
        :rows="monthRows"
        @select="navigate($event)"
      />
      <AgendaList
        v-if="display.length"
        :zone="zone"
        :items="display"
        :palette="palette"
        @select="selected = $event"
      />
      <AsyncState
        v-else-if="!status && items.length"
        state="empty"
        :message="
          monthly ? 'Keine passenden Termine an diesem Tag.' : 'Keine passenden Termine in dieser Woche.'
        "
      />
    </section>
    <DetailInspector
      :open="!!selected"
      :title="selected?.title ?? 'Termin'"
      @update:open="!$event && (selected = undefined)"
    >
      <template #metadata
        ><Badge>{{
          selected?.job ? 'Auftrag' : selected?.published ? 'Veranstaltung' : 'Privat'
        }}</Badge></template
      >
      <div v-if="selected" class="grid gap-3 text-sm">
        <p>{{ full.format(new Date(selected.start)) }} – {{ full.format(new Date(selected.end)) }}</p>
        <p class="whitespace-pre-line wrap-anywhere">{{ selected.description }}</p>
        <Button v-if="selected.event?.link_url" as-child variant="outline"
          ><a :href="selected.event.link_url" target="_blank" rel="noopener noreferrer"
            >Veranstaltungslink öffnen</a
          ></Button
        >
        <Button v-if="selected.event" variant="outline" @click="saveEvent">Als ICS herunterladen</Button>
        <Button v-if="meeting" as-child variant="outline"
          ><a :href="meeting" target="_blank" rel="noopener noreferrer">Besprechung öffnen</a></Button
        >
        <Button v-if="!compact && selected.personal?.version" variant="outline" @click="edit(selected)"
          >Termin bearbeiten</Button
        >
        <Button v-if="selected.job" as-child
          ><NuxtLink :to="{ path: '/jobs', query: { job: selected.job } }">Auftrag öffnen</NuxtLink></Button
        >
      </div></DetailInspector
    >
    <AppointmentEditor
      v-if="editor"
      :day="first"
      :item="editor.item"
      @close="editor = undefined"
      @saved="completed"
    />
  </div>
</template>
