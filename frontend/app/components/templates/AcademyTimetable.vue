<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue'
import { calendarFile } from '../../../shared/calendar/ical'
import PageTitle from '~/components/atoms/PageTitle.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import {
  academyTimetableRequestSchema,
  readTimetable,
  shiftDay,
  type AcademyTimetableCursor,
} from '~/lib/academy-timetable'
import { localMinute } from '~/lib/agenda-command'
import { courseTime } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { getDateTimeFormatter } from '~/lib/format-cache'

const { capabilities, state, refresh } = useInstallation()
const from = ref(localMinute(new Date()).slice(0, 10))
const until = ref(shiftDay(from.value, 6))
const invalid = ref(false)
const search = ref('')
const deliveryFilter = ref<'all' | 'online' | 'onsite'>('all')
const deliveryItems: PortalSelectItem[] = [
  selectItem('Alle Formate', 'all'),
  selectItem('Online', 'online'),
  selectItem('Präsenz', 'onsite'),
]
function onDeliveryFilterChange(raw: unknown) {
  const next = fromSelectValue(raw)
  if (next === 'all' || next === 'online' || next === 'onsite') deliveryFilter.value = next
}
const filter = shallowRef({ p_from: from.value, p_until: until.value, pages: [] as AcademyTimetableCursor[] })
const { value, status, reload } = useCourseQuery(
  () => (capabilities.value?.academy ? JSON.stringify(filter.value) : ''),
  (ctx) => {
    const { p_from, p_until, pages } = filter.value
    const cursor = pages.at(-1)
    return readTimetable(ctx, {
      p_from,
      p_until,
      ...(cursor && { p_after_start: cursor.start, p_after_id: cursor.id }),
    })
  },
  { cacheKey: 'academy:timetable' },
)

const filteredRows = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return (value.value?.rows ?? []).filter((row) => {
    if (deliveryFilter.value !== 'all' && row.delivery_type !== deliveryFilter.value) return false
    if (!term) return true
    return [row.course_title, row.venue].some((text) => text.toLocaleLowerCase('de').includes(term))
  })
})

const groupedDays = computed(() => {
  const groups = new Map<string, { key: string; label: string; rows: typeof filteredRows.value }>()
  for (const row of filteredRows.value) {
    const date = new Date(row.starts_at)
    const key = getDateTimeFormatter('en-CA', {
      timeZone: row.time_zone,
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
    }).format(date)
    let group = groups.get(key)
    if (!group) {
      const label = getDateTimeFormatter('de-DE', {
        timeZone: row.time_zone,
        weekday: 'long',
        day: 'numeric',
        month: 'long',
        year: 'numeric',
      }).format(date)
      group = { key, label, rows: [] }
      groups.set(key, group)
    }
    group.rows.push(row)
  }
  return [...groups.values()].sort((a, b) => a.key.localeCompare(b.key))
})

function applyPreset(preset: 'today' | 'week' | 'next7' | 'month') {
  const now = new Date()
  const today = localMinute(now).slice(0, 10)
  if (preset === 'today') {
    from.value = today
    until.value = today
  } else if (preset === 'week') {
    const dayOfWeek = now.getDay()
    const mondayOffset = dayOfWeek === 0 ? -6 : 1 - dayOfWeek
    const start = shiftDay(today, mondayOffset)
    from.value = start
    until.value = shiftDay(start, 6)
  } else if (preset === 'next7') {
    from.value = today
    until.value = shiftDay(today, 6)
  } else {
    const year = now.getFullYear()
    const month = String(now.getMonth() + 1).padStart(2, '0')
    const lastDay = new Date(year, now.getMonth() + 1, 0).getDate()
    from.value = `${year}-${month}-01`
    until.value = `${year}-${month}-${String(Math.min(lastDay, 31)).padStart(2, '0')}`
  }
  apply(0)
}

function apply(direction = 0) {
  const { p_from, p_until } = filter.value
  const step = ((Date.parse(p_until) - Date.parse(p_from)) / 86400000 + 1) * direction
  const request = {
    p_from: step ? shiftDay(p_from, step) : from.value,
    p_until: step ? shiftDay(p_until, step) : until.value,
  }
  invalid.value = !academyTimetableRequestSchema.safeParse(request).success
  if (!invalid.value) {
    from.value = request.p_from
    until.value = request.p_until
    filter.value = { ...request, pages: [] }
  }
}

function page(next?: AcademyTimetableCursor | null) {
  const data = filter.value
  filter.value = { ...data, pages: next ? [...data.pages, next] : data.pages.slice(0, -1) }
}

function exportCsv() {
  if (!filteredRows.value.length) return
  downloadCsv(
    'luminovia-unterrichtstermine.csv',
    ['Kurs', 'Beginn', 'Ende', 'Zeitzone', 'Format', 'Ort'],
    filteredRows.value.map((row) => [
      row.course_title,
      courseTime(row.starts_at, row.time_zone),
      courseTime(row.ends_at, row.time_zone),
      row.time_zone,
      row.delivery_type === 'online' ? 'Online' : 'Präsenz',
      row.venue,
    ]),
  )
}

function exportIcs() {
  const events = filteredRows.value
    .filter((row) => Date.parse(row.ends_at) > Date.parse(row.starts_at))
    .map((row) => ({
      id: row.session_id,
      kind: 'assignment' as const,
      title: row.course_title,
      starts_at: row.starts_at,
      ends_at: row.ends_at,
      time_zone: row.time_zone,
    }))
  if (!events.length) return
  saveBlob(
    new Blob([calendarFile(events, 'Unterrichtstermine')], { type: 'text/calendar;charset=utf-8' }),
    'luminovia-unterrichtstermine.ics',
  )
}
</script>

<template>
  <section class="mx-auto grid max-w-5xl gap-4">
    <PageTitle title="Unterrichtstermine" :level="2" />
    <AsyncState
      v-if="!capabilities?.academy"
      :state="state === 'ready' ? 'denied' : state"
      @retry="refresh"
    />
    <template v-else>
      <div class="flex flex-wrap gap-1.5" role="group" aria-label="Zeitraum-Vorlagen">
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="applyPreset('today')"
          >Heute</UButton
        >
        <UButton size="sm" color="neutral" variant="outline" class="rounded-full" @click="applyPreset('week')"
          >Diese Woche</UButton
        >
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="applyPreset('next7')"
          >Nächste 7 Tage</UButton
        >
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="applyPreset('month')"
          >Dieser Monat</UButton
        >
      </div>
      <form class="grid min-w-0 items-end gap-3 text-sm sm:grid-cols-3" @submit.prevent="apply()">
        <label
          >Von<UInput
            :model-value="from"
            type="date"
            required
            @update:model-value="from = String($event ?? '')"
        /></label>
        <label
          >Bis<UInput
            :model-value="until"
            type="date"
            required
            @update:model-value="until = String($event ?? '')"
        /></label>
        <UButton type="submit" color="primary" class="rounded-full">Anzeigen</UButton>
      </form>
      <div class="flex flex-wrap items-center gap-2">
        <SearchField
          v-model="search"
          class="min-w-48 flex-1"
          label="Termine durchsuchen"
          placeholder="Kurs oder Ort suchen …"
        />
        <USelect
          :model-value="deliveryFilter"
          :items="deliveryItems"
          value-key="value"
          label-key="label"
          aria-label="Durchführungsart filtern"
          class="w-auto min-w-36"
          @update:model-value="onDeliveryFilterChange"
        />
      </div>
      <p v-if="invalid" role="alert" class="text-danger">
        Bitte einen Zeitraum von höchstens 31 Tagen auswählen.
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <UButton color="neutral" variant="outline" class="rounded-full" @click="apply(-1)"
          >Vorheriger Zeitraum</UButton
        >
        <UButton color="neutral" variant="outline" class="rounded-full" @click="apply(1)"
          >Nächster Zeitraum</UButton
        >
        <UButton color="neutral" variant="ghost" class="rounded-full" @click="reload">Aktualisieren</UButton>
        <div v-if="filteredRows.length" class="ml-auto flex flex-wrap gap-1.5">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportCsv"
          >
            CSV
          </UButton>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportIcs"
          >
            ICS
          </UButton>
        </div>
      </div>
      <AsyncState v-if="!value" :state="status" variant="rows" :count="4" @retry="reload" />
      <template v-else>
        <AsyncState v-if="!filteredRows.length" state="empty" />
        <div v-else class="grid gap-4">
          <section v-for="day in groupedDays" :key="day.key" class="grid gap-2">
            <header class="flex flex-wrap items-center gap-2 px-1">
              <h2 class="font-display text-base font-semibold tracking-tight">{{ day.label }}</h2>
              <UBadge color="neutral" variant="soft" class="tabular-nums">{{ day.rows.length }}</UBadge>
            </header>
            <UCard
              :class="[portalCardClass({ accent: 'blue' }), 'overflow-hidden']"
              :ui="{ body: 'divide-y divide-hairline/80 p-0' }"
            >
              <NuxtLink
                v-for="row in day.rows"
                :key="row.session_id"
                :to="{ path: '/lms', query: { run: row.course_run_id } }"
                class="list-row-virtual grid min-w-0 gap-1 px-5 py-4 text-sm transition-colors wrap-anywhere hover:bg-muted/40 hover:text-primary"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <h3 class="font-display font-semibold">{{ row.course_title }}</h3>
                  <UBadge
                    :color="row.delivery_type === 'online' ? 'info' : 'neutral'"
                    :variant="row.delivery_type === 'online' ? 'subtle' : 'outline'"
                  >
                    {{ row.delivery_type === 'online' ? 'Online' : 'Präsenz' }}
                  </UBadge>
                </div>
                <p class="tabular-nums">
                  {{ courseTime(row.starts_at, row.time_zone) }} –
                  {{ courseTime(row.ends_at, row.time_zone) }} · {{ row.time_zone }}
                </p>
                <p v-if="row.venue" class="text-muted-foreground">{{ row.venue }}</p>
              </NuxtLink>
            </UCard>
          </section>
        </div>
        <nav
          v-if="value.next || filter.pages.length"
          class="flex items-center justify-between"
          aria-label="Terminseiten"
        >
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="!filter.pages.length"
            @click="page()"
            >Zurück</UButton
          >
          Seite {{ filter.pages.length + 1 }}
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="!value.next"
            @click="page(value.next)"
            >Weiter</UButton
          >
        </nav>
      </template>
    </template>
  </section>
</template>
