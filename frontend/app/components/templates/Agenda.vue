<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { localDay, windowRows, type Appointment } from '~/lib/agenda'
import DateToolbar from '~/components/molecules/DateToolbar.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AgendaList from '~/components/organisms/AgendaList.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
const props = defineProps<{ compact?: boolean }>()
const client = usePortal()
const { session } = usePortalAuth()
const first = ref(localDay(new Date()))
const selected = ref<Appointment>()
const items = ref<Appointment[]>([])
const status = ref<'loading' | 'unavailable' | 'denied' | 'empty'>()
const refresh = ref(0)
const date = new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'short', year: 'numeric' })
const full = new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short' })
const label = computed(() => date.formatRange(first.value, localDay(first.value, 6)))
function move(n: number) {
  first.value = n ? localDay(first.value, 7 * n) : localDay(new Date())
}
watch(
  [first, () => session.value?.user.id, refresh],
  async ([from, actor], _, cleanup) => {
    selected.value = undefined
    items.value = []
    if (!actor || !client) {
      status.value = 'denied'
      return
    }
    const controller = new AbortController()
    cleanup(() => controller.abort())
    status.value = 'loading'
    try {
      const rows = await Promise.all(
        (['personal', 'assignments'] as const).map((kind) =>
          windowRows(client, actor, kind, from, localDay(from, 7), controller.signal),
        ),
      )
      if (controller.signal.aborted) return
      items.value = rows.flat().sort((a, b) => Date.parse(a.start) - Date.parse(b.start))
      status.value = items.value.length ? undefined : 'empty'
    } catch (error) {
      if (!controller.signal.aborted)
        status.value = (error as { code?: string })?.code === '42501' ? 'denied' : 'unavailable'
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
      <DateToolbar v-else :label="label" @move="move" />
      <AsyncState
        v-if="status"
        :state="status"
        :message="
          status === 'empty'
            ? 'Keine persönlichen Termine oder bestätigten Aufträge in dieser Woche.'
            : undefined
        "
        @retry="refresh++"
      />
      <AgendaList v-else :items="items" @select="selected = $event" />
    </section>
    <DetailInspector
      :open="!!selected"
      :title="selected?.title ?? 'Termin'"
      @update:open="!$event && (selected = undefined)"
    >
      <template #metadata
        ><Badge>{{ selected?.job ? 'Auftrag' : 'Privat' }}</Badge></template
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
