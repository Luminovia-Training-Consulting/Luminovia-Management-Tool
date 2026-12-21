<script setup lang="ts">
import { ref, shallowRef, computed, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import { z } from 'zod'
import { RefreshCw, X } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import AppointmentEditor from '~/components/templates/AppointmentEditor.vue'
import { meetingHref } from '~/lib/agenda-command'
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
const props = defineProps<{ compact?: boolean }>()
const client = usePortal()
const { session, authenticated } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const today = dayKey(new Date())
const day = computed(() =>
  !props.compact && calendarDate(route.query.day) ? String(route.query.day) : today,
)
const first = computed(() => calendarDate(day.value)!)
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
const status = ref<'loading' | 'unavailable' | 'denied' | 'empty'>()
const refresh = ref(0)
const date = new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'short', year: 'numeric' })
const full = new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short' })
const label = computed(() => date.formatRange(first.value, localDay(first.value, 6)))
function move(n: number) {
  navigate(dayKey(n ? localDay(first.value, 7 * n) : new Date()))
}
watch([day, shared, () => session.value?.user.id], () => {
  search.value = ''
  editor.value = undefined
  saved.value = false
})
watch(
  [first, () => (authenticated.value ? session.value?.user.id : undefined), shared, refresh],
  async ([from, actor, courses], _, cleanup) => {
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
    const to = localDay(from, 7)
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
          ? 'Keine Kurstermine oder Veranstaltungen in dieser Woche.'
          : 'Keine persönlichen Termine oder bestätigten Aufträge in dieser Woche.'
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
          @move="move"
          @jump="navigate"
          @update:shared="navigate(day, $event, '')"
          @create="edit()"
        />
        <div class="flex flex-wrap items-center gap-2">
          <SearchField
            v-model="search"
            class="min-w-0 flex-1"
            label="Termine dieser Woche durchsuchen"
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
        </div>
        <p v-if="saved" role="status" class="text-sm text-success">Kalender aktualisiert.</p>
      </template>
      <p v-if="status === 'loading' && items.length" role="status" class="text-sm text-muted-foreground">
        Weitere Termine werden geladen …
      </p>
      <AsyncState v-else-if="status" :state="status" :message="message" @retry="refresh++" />
      <AgendaList v-if="visible.length" :items="visible" @select="selected = $event" />
      <AsyncState
        v-else-if="!status && items.length"
        state="empty"
        message="Keine passenden Termine in dieser Woche."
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
