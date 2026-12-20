<script setup lang="ts">
import { ref, shallowRef, computed, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { localDay, windowRows, assignmentRows, courseRows, eventRows, type Appointment } from '~/lib/agenda'
import DateToolbar from '~/components/molecules/DateToolbar.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AgendaList from '~/components/organisms/AgendaList.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
const props = defineProps<{ compact?: boolean }>()
const client = usePortal()
const { session, authenticated } = usePortalAuth()
const shared = ref(false)
const message = ref<string>()
const first = ref(localDay(new Date()))
const selected = ref<Appointment>()
const items = shallowRef<Appointment[]>([])
const status = ref<'loading' | 'unavailable' | 'denied' | 'empty'>()
const refresh = ref(0)
const date = new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'short', year: 'numeric' })
const full = new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short' })
const label = computed(() => date.formatRange(first.value, localDay(first.value, 6)))
function move(n: number) {
  first.value = n ? localDay(first.value, 7 * n) : localDay(new Date())
}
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
      <DateToolbar v-else v-model:shared="shared" :label="label" @move="move" />
      <p v-if="status === 'loading' && items.length" role="status" class="text-sm text-muted-foreground">
        Weitere Termine werden geladen …
      </p>
      <AsyncState v-else-if="status" :state="status" :message="message" @retry="refresh++" />
      <AgendaList v-if="items.length" :items="items" @select="selected = $event" />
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
        <Button v-if="selected.job" as-child
          ><NuxtLink :to="{ path: '/jobs', query: { job: selected.job } }">Auftrag öffnen</NuxtLink></Button
        >
      </div></DetailInspector
    >
  </div>
</template>
