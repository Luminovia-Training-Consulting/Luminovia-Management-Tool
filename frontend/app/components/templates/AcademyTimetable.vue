<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import PageTitle from '~/components/atoms/PageTitle.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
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

const { capabilities, state, refresh } = useInstallation()
const from = ref(localMinute(new Date()).slice(0, 10))
const until = ref(shiftDay(from.value, 6))
const invalid = ref(false)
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
)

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
      <form class="grid min-w-0 items-end gap-3 text-sm sm:grid-cols-3" @submit.prevent="apply()">
        <label>Von<Input v-model="from" type="date" required /></label>
        <label>Bis<Input v-model="until" type="date" required /></label>
        <Button type="submit" shape="pill">Anzeigen</Button>
      </form>
      <p v-if="invalid" role="alert" class="text-danger">
        Bitte einen Zeitraum von höchstens 31 Tagen auswählen.
      </p>
      <div class="flex flex-wrap gap-2">
        <Button variant="outline" shape="pill" @click="apply(-1)">Vorheriger Zeitraum</Button>
        <Button variant="outline" shape="pill" @click="apply(1)">Nächster Zeitraum</Button>
        <Button variant="ghost" shape="pill" @click="reload">Aktualisieren</Button>
      </div>
      <AsyncState v-if="!value" :state="status" @retry="reload" />
      <template v-else>
        <AsyncState v-if="!value.rows.length" state="empty" />
        <Card v-else accent="blue" class="divide-y divide-hairline/80 overflow-hidden rounded-2xl p-0">
          <NuxtLink
            v-for="row in value.rows"
            :key="row.session_id"
            :to="{ path: '/lms', query: { run: row.course_run_id } }"
            class="list-row-virtual grid min-w-0 gap-1 px-5 py-4 text-sm transition-colors wrap-anywhere hover:bg-muted/40 hover:text-primary"
          >
            <h2 class="font-display font-semibold">{{ row.course_title }}</h2>
            <p>
              {{ courseTime(row.starts_at, row.time_zone) }} – {{ courseTime(row.ends_at, row.time_zone) }} ·
              {{ row.time_zone }}
            </p>
            <p class="text-muted-foreground">
              {{ row.delivery_type === 'online' ? 'Online' : 'Präsenz' }} {{ row.venue }}
            </p>
          </NuxtLink>
        </Card>
        <nav
          v-if="value.next || filter.pages.length"
          class="flex items-center justify-between"
          aria-label="Terminseiten"
        >
          <Button variant="outline" shape="pill" :disabled="!filter.pages.length" @click="page()"
            >Zurück</Button
          >
          Seite {{ filter.pages.length + 1 }}
          <Button variant="outline" shape="pill" :disabled="!value.next" @click="page(value.next)"
            >Weiter</Button
          >
        </nav>
      </template>
    </template>
  </section>
</template>
