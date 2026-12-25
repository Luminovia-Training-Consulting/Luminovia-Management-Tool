<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import { useQuery } from '@tanstack/vue-query'
import AgendaCompactHeader from '~/components/molecules/AgendaCompactHeader.vue'
import type { AgendaCategoryFilter } from '~/components/molecules/AgendaSearchBar.vue'
import AgendaDetailPanel from '~/components/organisms/AgendaDetailPanel.vue'
import AgendaResults from '~/components/organisms/AgendaResults.vue'
import AgendaWorkspaceHeader from '~/components/organisms/AgendaWorkspaceHeader.vue'
import { useAgendaBuckets } from '~/composables/agenda/useAgendaBuckets'
import { useAgendaInteractions } from '~/composables/agenda/useAgendaInteractions'
import { useAgendaProfileZone } from '~/composables/agenda/useAgendaProfileZone'
import { useAgendaScopeAndRoute } from '~/composables/agenda/useAgendaScopeAndRoute'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { dayKey, deduplicateAgendaRows, filterAgenda, localDay } from '~/lib/agenda'
import type { AgendaScope } from '~/lib/agenda-cache'
import { meetingHref } from '~/lib/agenda-command'
import { monthlyAppointments, readColors, type Palette } from '~/lib/agenda-display'
import { matchesAgendaCategory } from '~/lib/agenda-ics'
import { agendaRange } from '~/lib/agenda-tools'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { canReadOrders } from '~/lib/orders'
import {
  DEFAULT_QUERY_GC_MS,
  invalidatePortalQueriesForUser,
  portalQueryClient,
  portalQueryKey,
  setPortalQueryData,
} from '~/lib/query-client'
import { calendarCourseHref } from '../../../shared/calendar/course-calendar-link'

const AppointmentEditor = defineAsyncComponent(() => import('~/components/templates/AppointmentEditor.vue'))
const AgendaTools = defineAsyncComponent(() => import('./AgendaTools.vue'))
const AgendaAvailability = defineAsyncComponent(() => import('./AgendaAvailability.vue'))
const OfflineSchedulePanel = defineAsyncComponent(() => import('./OfflineSchedulePanel.vue'))

const COLOR_PREFS_TTL_MS = 5 * 60_000
const props = defineProps<{ compact?: boolean; defaultScope?: AgendaScope }>()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const today = dayKey(new Date())
const availabilityOpen = ref(false)
const offlineOpen = ref(false)
const search = ref('')
const categoryFilter = ref<AgendaCategoryFilter>('all')

const nav = useAgendaScopeAndRoute({
  compact: () => Boolean(props.compact),
  defaultScope: () => props.defaultScope,
  today,
})
const { zone } = useAgendaProfileZone(nav.actorId, nav.rolesLoaded, nav.isGuestOnly)
const range = computed(() =>
  nav.monthly.value
    ? agendaRange(nav.days.value[0]!, nav.days.value.at(-1)!, zone.value)
    : agendaRange(nav.day.value, dayKey(localDay(nav.first.value, 6)), zone.value),
)
const createCourse = computed(() =>
  calendarCourseHref({
    starts_at: nav.day.value + 'T09:00',
    ends_at: nav.day.value + 'T17:00',
    time_zone: zone.value,
  }),
)
const colorsQueryKey = computed(() => portalQueryKey(nav.actorId.value, nav.permKey.value, 'agenda-colors'))
const colorsQuery = useQuery<Palette>(
  {
    queryKey: colorsQueryKey,
    enabled: computed(() =>
      Boolean(
        nav.actorId.value &&
        client &&
        session.value &&
        !props.compact &&
        (nav.isStaffOrAdmin.value ||
          (nav.rolesLoaded.value && !nav.isGuestOnly.value && !nav.isParticipantOnly.value)),
      ),
    ),
    staleTime: COLOR_PREFS_TTL_MS,
    gcTime: Math.max(COLOR_PREFS_TTL_MS, DEFAULT_QUERY_GC_MS),
    retry: false,
    queryFn: ({ signal }) => {
      const latest = session.value
      if (!client || !latest || !nav.actorId.value || latest.user.id !== nav.actorId.value) {
        return Promise.reject(new Error('denied'))
      }
      return readColors({ client, session: latest, signal })
    },
  },
  portalQueryClient,
)
const palette = computed<Palette | undefined>(() =>
  nav.actorId.value && !props.compact ? colorsQuery.data.value : undefined,
)
function onColorsSaved(next: Palette) {
  if (!nav.actorId.value) return
  setPortalQueryData(colorsQueryKey.value, next)
  invalidatePortalQueriesForUser(nav.actorId.value, 'agenda-colors')
}

const { agendaViewState, refetchActive, prefetchStep } = useAgendaBuckets({
  compact: () => Boolean(props.compact),
  actorId: nav.actorId,
  permKey: nav.permKey,
  scope: nav.scope,
  shared: nav.shared,
  zone,
  day: nav.day,
  first: nav.first,
  monthly: nav.monthly,
  visibleMonths: nav.visibleMonths,
  range,
  canReadCalendar: nav.canReadCalendar,
  canSwitchScope: nav.canSwitchScope,
  rolesLoaded: nav.rolesLoaded,
  isStaffOrAdmin: nav.isStaffOrAdmin,
  isTeaching: nav.isTeaching,
})

const items = computed(() => agendaViewState.value.items)
const canOpenOrders = computed(() => canReadOrders(nav.sessionRoles.value, permissions.value))
const visible = computed(() =>
  deduplicateAgendaRows(
    filterAgenda(items.value, search.value, nav.run.value).filter((row) =>
      matchesAgendaCategory(row, categoryFilter.value),
    ),
  ),
)
const monthRows = computed(() => monthlyAppointments(nav.days.value, zone.value, visible.value))
const weekRows = computed(() =>
  nav.monthly.value ? undefined : monthlyAppointments(nav.weekDays.value, zone.value, visible.value),
)
const ui = useAgendaInteractions({
  compact: () => Boolean(props.compact),
  zone,
  day: nav.activeDay,
  first: nav.activeDate,
  monthly: nav.monthly,
  shared: nav.shared,
  activeDay: nav.activeDay,
  activeDate: nav.activeDate,
  visible,
  monthRows,
  search,
  availabilityOpen,
  navigate: nav.navigate,
})

const meeting = computed(() => meetingHref(ui.selected.value?.personal?.meeting ?? ''))
const hasMonthRows = computed(() => {
  for (const list of monthRows.value.values()) if (list.length) return true
  return false
})
const selectedDayItems = computed(() =>
  nav.monthly.value ? (monthRows.value.get(nav.activeDay.value) ?? []) : [],
)
const dayPanelOpen = computed(() => nav.monthly.value && ui.isDesktop.value && !props.compact)
const dayLabelFormatter = getDateTimeFormatter('de-DE', {
  weekday: 'long',
  day: 'numeric',
  month: 'long',
  year: 'numeric',
})
const selectedDayLabel = computed(() => dayLabelFormatter.format(nav.activeDate.value))
const display = computed(() =>
  !nav.monthly.value
    ? visible.value
    : selectedDayItems.value.length || hasMonthRows.value
      ? selectedDayItems.value
      : visible.value,
)
const date = getDateTimeFormatter('de-DE', { day: 'numeric', month: 'short', year: 'numeric' })
const full = computed(() =>
  getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeStyle: 'short', timeZone: zone.value }),
)
const selectedRange = computed(() =>
  ui.selected.value
    ? `${full.value.format(new Date(ui.selected.value.start))} – ${full.value.format(new Date(ui.selected.value.end))}`
    : '',
)
const label = computed(() =>
  nav.monthly.value
    ? nav.first.value.toLocaleDateString('de-DE', { month: 'long', year: 'numeric' })
    : date.formatRange(nav.first.value, localDay(nav.first.value, 6)),
)

watch([nav.activeDay, visible], () => {
  const current = ui.selected.value
  if (!current) return
  const present = visible.value.some((row) => row.id === current.id && !!row.job === !!current.job)
  const sameDay =
    !nav.monthly.value ||
    Boolean(
      monthRows.value
        .get(nav.activeDay.value)
        ?.some((row) => row.id === current.id && !!row.job === !!current.job),
    )
  if (!present || !sameDay) ui.selected.value = undefined
})
watch([range, nav.shared, nav.actorId], ([, nextShared, nextUser], prev) => {
  search.value = ''
  ui.editor.value = undefined
  ui.actionError.value = ''
  ui.selected.value = undefined
  if (prev && (nextShared !== prev[1] || nextUser !== prev[2])) categoryFilter.value = 'all'
  if (prev && nextUser !== prev[2]) ui.saved.value = false
})
watch(
  () => [agendaViewState.value.allDenied, items.value.length] as const,
  ([allDenied, count]) => {
    if (allDenied && !count) ui.selected.value = undefined
  },
)
</script>
<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-5">
      <AgendaCompactHeader
        v-if="props.compact"
        :label="label"
        :shared="nav.shared.value"
        :can-switch-scope="nav.canSwitchScope.value"
        @update:shared="nav.setCompactScope"
      />
      <AgendaWorkspaceHeader
        v-else
        v-model:search="search"
        v-model:category="categoryFilter"
        :shared="nav.shared.value"
        :day="nav.day.value"
        :label="label"
        :monthly="nav.monthly.value"
        :loading="agendaViewState.status === 'loading' || agendaViewState.hydrating"
        :has-run-filter="!!nav.run.value"
        :can-plan-course="nav.shared.value && permissions.includes('courses.manage')"
        :create-course-href="createCourse"
        :zone="zone"
        :export-disabled="!visible.length"
        :saved="ui.saved.value"
        :action-error="ui.actionError.value"
        @toggle-view="nav.toggleView"
        @move="ui.move"
        @prefetch="prefetchStep"
        @navigate="nav.navigate"
        @update-shared="nav.selectScope"
        @create="ui.edit()"
        @refresh="refetchActive"
        @clear-run="nav.navigate(nav.day.value, true, '')"
        @export-ics="ui.exportVisibleIcs"
        @open-availability="availabilityOpen = true"
      >
        <template #tools>
          <AgendaTools
            :key="session?.user.id"
            v-model:zone="zone"
            :day="nav.day.value"
            :from="range.start"
            :to="range.end"
            @colors="onColorsSaved"
            @changed="ui.toolsChanged"
          />
          <UButton
            v-if="nav.actorId.value"
            type="button"
            color="neutral"
            variant="outline"
            icon="i-lucide-wifi-off"
            class="shrink-0 rounded-full"
            @click="offlineOpen = true"
          >
            Offline-Plan
          </UButton>
        </template>
      </AgendaWorkspaceHeader>
      <AgendaResults
        :status="agendaViewState.status"
        :hydrating="agendaViewState.hydrating"
        :message="agendaViewState.message"
        :warning="agendaViewState.warning"
        :warning-can-retry="agendaViewState.warningCanRetry"
        :monthly="nav.monthly.value"
        :compact="props.compact"
        :hide-list="dayPanelOpen"
        :can-open-orders="canOpenOrders"
        :day="nav.activeDay.value"
        :days="nav.days.value"
        :week-days="nav.weekDays.value"
        :zone="zone"
        :palette="palette"
        :month-rows="monthRows"
        :week-rows="weekRows"
        :items="items"
        :display="display"
        :selected="ui.selected.value"
        @retry="refetchActive"
        @navigate="ui.selectDay"
        @select="ui.selected.value = $event"
        @open="ui.open"
      />
    </section>
    <AgendaDetailPanel
      :selected="ui.selected.value"
      :day-items="display"
      :day-label="selectedDayLabel"
      :day-panel-open="dayPanelOpen"
      :zone="zone"
      :palette="palette"
      :range-label="selectedRange"
      :meeting="meeting"
      :compact="compact"
      :busy="ui.actionBusy.value"
      :can-open-orders="canOpenOrders"
      @close="ui.selected.value = undefined"
      @select="ui.selected.value = $event"
      @save-event="ui.saveEvent"
      @edit="ui.edit"
      @duplicate="ui.runPersonalAction($event, 'duplicate')"
      @remove="ui.runPersonalAction($event, 'delete')"
    />
    <AppointmentEditor
      v-if="ui.editor.value"
      :day="nav.activeDate.value"
      :item="ui.editor.value.item"
      @close="ui.editor.value = undefined"
      @saved="ui.completed"
    />
    <UModal
      v-if="!props.compact"
      v-model:open="availabilityOpen"
      :ui="{
        content: 'max-h-[92dvh] w-[min(64rem,calc(100%-2rem))] max-w-none',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain',
      }"
      title="Verfügbarkeit & Team"
      description="Eigene Verfügbarkeiten pflegen und freigegebene Team-Kapazitäten einsehen."
    >
      <template #body>
        <AgendaAvailability
          v-if="availabilityOpen"
          :from="range.start"
          :to="range.end"
          :zone="zone"
          @changed="ui.toolsChanged"
        />
      </template>
    </UModal>
    <USlideover
      v-if="!props.compact"
      v-model:open="offlineOpen"
      title="Unterrichtsplan offline bereithalten"
      description="Explizite, zeitlich begrenzte Unterrichtsvorschau für die nächsten 30 Tage."
      :ui="{ content: 'w-full max-w-lg' }"
    >
      <template #body>
        <OfflineSchedulePanel
          v-if="offlineOpen && nav.actorId.value"
          :actor="nav.actorId.value"
          :zone="zone"
          embedded
        />
      </template>
      <template #footer>
        <div class="flex justify-end">
          <UButton color="neutral" variant="outline" @click="offlineOpen = false">Schließen</UButton>
        </div>
      </template>
    </USlideover>
  </div>
</template>
