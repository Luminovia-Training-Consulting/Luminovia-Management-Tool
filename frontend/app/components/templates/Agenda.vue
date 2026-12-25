<script setup lang="ts">
import { ref, shallowRef, computed, defineAsyncComponent, onMounted, onUnmounted, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import { useToast } from '#imports'
import { queryOptions, useQueries, useQuery, type QueryKey } from '@tanstack/vue-query'
import { z } from 'zod'
import { addMonths, format, parseISO } from 'date-fns'
import { getDateTimeFormatter } from '~/lib/format-cache'
import {
  DEFAULT_QUERY_GC_MS,
  invalidateDomainQueries,
  invalidatePortalQueriesForUser,
  portalQueryClient,
  portalQueryKey,
  setPortalQueryData,
} from '~/lib/query-client'
import {
  AGENDA_FRESH_TTL_MS,
  AGENDA_STALE_WINDOW_MS,
  adjacentMonths,
  agendaBucketQueryKey,
  agendaSourceNames,
  monthsForDayRange,
  monthWindowBounds,
  removeAgendaBucket,
  sliceAppointmentsToRange,
  type AgendaScope,
  type AgendaSourceName,
} from '~/lib/agenda-cache'
import { agendaRange } from '~/lib/agenda-tools'
import { globalEventCalendarFile, calendarFile } from '../../../shared/calendar/ical'
import { validZone } from '../../../shared/courses/dates'
import { saveBlob } from '~/lib/document-download'
import {
  appointmentDraft,
  appointmentFailure,
  appointmentOperation,
  meetingHref,
  saveAppointment,
} from '~/lib/agenda-command'
import { calendarCourseHref } from '../../../shared/calendar/course-calendar-link'
import { canReadOrders } from '~/lib/orders'
import { accessDenied } from '~/lib/scoped-rpc'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import {
  calendarDate,
  createCalendarBundleLoader,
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

const props = defineProps<{ compact?: boolean; defaultScope?: AgendaScope }>()
const availabilityOpen = ref(false)
const client = usePortal()
const { session, authenticated, permissions } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const toast = useToast()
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
  clearIdlePrefetch()
  cleanupStaleDeniedKeys()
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
const activeEndDay = computed(() => dayKey(localDay(first.value, 6)))
const visibleMonths = computed(() =>
  monthly.value ? [month.value] : monthsForDayRange(day.value, activeEndDay.value),
)
const range = computed(() =>
  monthly.value
    ? agendaRange(days.value[0]!, days.value.at(-1)!, zone.value)
    : agendaRange(day.value, activeEndDay.value, zone.value),
)
const actorId = computed(() => (authenticated.value ? (session.value?.user.id ?? '') : ''))
const permKey = computed(() => permissions.value.join(','))
const colorsQueryKey = computed(() => portalQueryKey(actorId.value, permKey.value, 'agenda-colors'))
const colorsQuery = useQuery<Palette>(
  {
    queryKey: colorsQueryKey,
    enabled: computed(() => Boolean(actorId.value && client && session.value && !props.compact)),
    staleTime: COLOR_PREFS_TTL_MS,
    gcTime: Math.max(COLOR_PREFS_TTL_MS, DEFAULT_QUERY_GC_MS),
    retry: false,
    queryFn: ({ signal }) => {
      const actor = actorId.value
      const latest = session.value
      if (!client || !latest || !actor || latest.user.id !== actor) {
        return Promise.reject(new Error('denied'))
      }
      return readColors({ client, session: latest, signal })
    },
  },
  portalQueryClient,
)
const palette = computed<Palette | undefined>(() =>
  actorId.value && !props.compact ? colorsQuery.data.value : undefined,
)
function onColorsSaved(next: Palette) {
  if (!actorId.value) return
  setPortalQueryData(colorsQueryKey.value, next)
  invalidatePortalQueriesForUser(actorId.value, 'agenda-colors')
}
function toggleView() {
  void router.replace({
    query: { ...route.query, day: day.value, view: monthly.value ? 'week' : undefined },
  })
}
const shared = computed(() => {
  if (props.compact) return props.defaultScope === 'courses'
  if (route.query.scope === 'courses') return true
  if (route.query.scope === 'personal') return false
  return props.defaultScope === 'courses'
})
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
  const scopeParam = courses ? 'courses' : props.defaultScope === 'courses' ? 'personal' : undefined
  void router.replace({
    query: { ...route.query, day: value, scope: scopeParam, run: focus || undefined },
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
  invalidateDomainQueries('agenda', 'dashboard')
  editor.value = undefined
  saved.value = true
  actionError.value = ''
  search.value = ''
  if (shared.value || (date && date !== day.value)) navigate(date || day.value, false, '')
}
function toolsChanged() {
  invalidateDomainQueries('agenda', 'dashboard')
}
const sourceLabels: Record<AgendaSourceName, string> = {
  courses: 'Kurstermine',
  events: 'Veranstaltungen',
  personal: 'Persönliche Termine',
  assignments: 'Aufträge',
}
function formatSourceList(sources: Iterable<AgendaSourceName>): string {
  const labels = [...sources].map((source) => sourceLabels[source])
  if (labels.length <= 1) return labels[0] ?? 'Termine'
  if (labels.length === 2) return `${labels[0]} und ${labels[1]}`
  return `${labels.slice(0, -1).join(', ')} und ${labels.at(-1)}`
}
function emptyMessage(courses: boolean) {
  return courses
    ? 'Keine Kurstermine oder Veranstaltungen in diesem Zeitraum.'
    : 'Keine persönlichen Termine oder bestätigten Aufträge in diesem Zeitraum.'
}
let bundleLoader:
  | { client: NonNullable<typeof client>; loader: ReturnType<typeof createCalendarBundleLoader> }
  | undefined
function getBundleLoader() {
  if (!client) return undefined
  if (!bundleLoader || bundleLoader.client !== client) {
    bundleLoader = { client, loader: createCalendarBundleLoader(client) }
  }
  return bundleLoader.loader
}
function sourceLoader(
  actor: string,
  source: AgendaSourceName,
  from: Date,
  to: Date,
): (sharedSignal: AbortSignal) => Promise<Appointment[]> {
  if (!client) return () => Promise.reject(new Error('denied'))
  switch (source) {
    case 'courses':
      return (s) => {
        const firstPage = getBundleLoader()?.loadFirstPage(from, to, s)
        return courseRows(client, from, to, s, firstPage ? { includeEvents: true, firstPage } : undefined)
      }
    case 'events':
      return (s) => {
        const bundledFirstPage = getBundleLoader()?.getInflight(from, to, s)
        return eventRows(client, from, to, s, bundledFirstPage ? { bundledFirstPage } : undefined)
      }
    case 'personal':
      return (s) => windowRows(client, actor, 'personal', from, to, s)
    case 'assignments':
      return (s) => assignmentRows(client, actor, from, to, s)
  }
}
const scope = computed<AgendaScope>(() => (shared.value ? 'courses' : 'personal'))
type BucketTask = {
  actor: string
  month: string
  source: AgendaSourceName
  bounds: { start: Date; end: Date }
  queryKey: readonly ['portal', string, string, ...unknown[]]
}
const bucketTasks = computed<BucketTask[]>(() => {
  const actor = actorId.value
  if (!actor || !client) return []
  const currentScope = scope.value
  const currentZone = zone.value
  const currentPermKey = permKey.value
  const sources = agendaSourceNames(currentScope)
  const tasks: BucketTask[] = []
  for (const targetMonth of visibleMonths.value) {
    let bounds: { start: Date; end: Date }
    try {
      bounds = monthWindowBounds(targetMonth, currentZone)
    } catch {
      continue
    }
    for (const source of sources) {
      tasks.push({
        actor,
        month: targetMonth,
        source,
        bounds,
        queryKey: agendaBucketQueryKey(actor, currentPermKey, currentScope, targetMonth, source, currentZone),
      })
    }
  }
  return tasks
})
const sourceQueries = useQueries(
  {
    queries: () =>
      bucketTasks.value.map((task) =>
        queryOptions({
          queryKey: task.queryKey,
          enabled: Boolean(actorId.value && client),
          staleTime: AGENDA_FRESH_TTL_MS,
          gcTime: AGENDA_FRESH_TTL_MS + AGENDA_STALE_WINDOW_MS,
          retry: false,
          queryFn: async ({ signal }): Promise<Appointment[]> => {
            if (!client) throw new Error('denied')
            const rows = await sourceLoader(
              task.actor,
              task.source,
              task.bounds.start,
              task.bounds.end,
            )(signal)
            return sliceAppointmentsToRange(rows, task.bounds.start, task.bounds.end)
          },
        }),
      ),
  },
  portalQueryClient,
)
const agendaViewState = computed(() => {
  const tasks = bucketTasks.value
  const results = sourceQueries.value
  if (!actorId.value || !client) {
    return {
      items: [] as Appointment[],
      hydrating: false,
      status: 'denied' as 'loading' | 'unavailable' | 'denied' | 'empty' | undefined,
      message: undefined as string | undefined,
      warning: '',
      warningCanRetry: false,
      allSettled: false,
      hasFailures: false,
      allDenied: false,
      deniedKeys: [] as QueryKey[],
    }
  }
  const rawRows: Appointment[] = []
  const failures: unknown[] = []
  const failedSources = new Set<AgendaSourceName>()
  const failedDeniedSources = new Set<AgendaSourceName>()
  const failedTransientSources = new Set<AgendaSourceName>()
  const deniedKeys: QueryKey[] = []
  let fulfilledOrCachedCount = 0
  let anyFetching = false
  let anyPending = false

  for (let i = 0; i < tasks.length; i++) {
    const task = tasks[i]!
    const q = results[i]
    if (!q) {
      anyPending = true
      continue
    }
    if (q.isFetching) anyFetching = true
    if (q.isError) {
      failures.push(q.error)
      failedSources.add(task.source)
      if (accessDenied(q.error)) {
        failedDeniedSources.add(task.source)
        deniedKeys.push(task.queryKey)
      } else {
        failedTransientSources.add(task.source)
        if (q.data !== undefined) {
          rawRows.push(...q.data)
        }
      }
      continue
    }
    if (q.isPending) {
      anyPending = true
      continue
    }
    if (q.data !== undefined) {
      fulfilledOrCachedCount++
      rawRows.push(...q.data)
    }
  }

  const scopedItems = sliceAppointmentsToRange(rawRows, range.value.start, range.value.end)
  const allDenied = failures.length > 0 && failures.every((reason) => accessDenied(reason))
  const allSettled = tasks.length > 0 && !anyFetching && !anyPending

  let nextStatus: 'loading' | 'unavailable' | 'denied' | 'empty' | undefined
  let nextMessage: string | undefined
  let warning = ''
  let warningCanRetry = false

  if (failures.length) {
    const hasDataOrSuccess = fulfilledOrCachedCount > 0 || scopedItems.length > 0
    const failedLabel = formatSourceList(failedSources)
    const transientLabel = formatSourceList(failedTransientSources)
    const deniedLabel = formatSourceList(failedDeniedSources)
    if (hasDataOrSuccess) {
      nextStatus = undefined
      warningCanRetry = failedTransientSources.size > 0
      if (failedDeniedSources.size && failedTransientSources.size) {
        warning = `${transientLabel} konnten nicht geladen werden. Kein Zugriff auf ${deniedLabel}. Vorhandene Termine bleiben sichtbar.`
      } else if (allDenied) {
        warning = `Kein Zugriff auf ${deniedLabel}. Vorhandene Termine bleiben sichtbar.`
      } else {
        warning = `${transientLabel} konnten nicht geladen werden. Vorhandene Termine bleiben sichtbar.`
      }
    } else if (anyPending) {
      nextStatus = 'loading'
    } else {
      nextStatus = allDenied ? 'denied' : 'unavailable'
      nextMessage = allDenied
        ? `Kein Zugriff auf ${failedLabel}.`
        : `${failedLabel} konnten nicht geladen werden.`
    }
  } else if (anyPending) {
    nextStatus = 'loading'
  } else if (!scopedItems.length) {
    nextStatus = 'empty'
    nextMessage = emptyMessage(shared.value)
  }

  return {
    items: scopedItems,
    hydrating: anyFetching,
    status: nextStatus,
    message: nextMessage,
    warning,
    warningCanRetry,
    allSettled,
    hasFailures: failures.length > 0,
    allDenied,
    deniedKeys,
  }
})
const selected = shallowRef<Appointment>()
const meeting = computed(() => meetingHref(selected.value?.personal?.meeting ?? ''))
const items = computed(() => agendaViewState.value.items)
const message = computed(() => agendaViewState.value.message)
const loadWarning = computed(() => agendaViewState.value.warning)
const loadWarningCanRetry = computed(() => agendaViewState.value.warningCanRetry)
const status = computed(() => agendaViewState.value.status)
const hydrating = computed(() => agendaViewState.value.hydrating)
const needsOrderRoles = computed(
  () => !permissions.value.includes('jobs.manage') && items.value.some((row) => Boolean(row.job)),
)
const { roles: sessionRoles } = useSessionRoles(() => needsOrderRoles.value)
const canOpenOrders = computed(() => canReadOrders(sessionRoles.value, permissions.value))
function refetchActive() {
  if (!actorId.value || !client) return
  for (const task of bucketTasks.value) {
    void portalQueryClient.invalidateQueries({ queryKey: task.queryKey, exact: true, refetchType: 'active' })
  }
}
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
function isoDayInZone(iso: string, timeZone: string): string {
  const instant = parseISO(iso)
  if (Number.isNaN(instant.getTime())) return ''
  if (timeZone) {
    try {
      const parts = getDateTimeFormatter('en-US', {
        timeZone,
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
        calendar: 'gregory',
        numberingSystem: 'latn',
      }).formatToParts(instant)
      const year = parts.find((part) => part.type === 'year')?.value
      const monthPart = parts.find((part) => part.type === 'month')?.value
      const dayPart = parts.find((part) => part.type === 'day')?.value
      if (year && monthPart && dayPart) {
        return `${year.padStart(4, '0')}-${monthPart}-${dayPart}`
      }
    } catch {
      // Fall back to local calendar day if the provided time zone is unsupported.
    }
  }
  return dayKey(instant)
}
function shiftIsoDayByMonths(isoDay: string, offset: number): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(isoDay)
  if (!match) {
    const parsed = parseISO(isoDay)
    if (Number.isNaN(parsed.getTime())) return isoDay
    parsed.setHours(12, 0, 0, 0)
    return format(addMonths(parsed, offset), 'yyyy-MM-dd')
  }
  const anchor = new Date(0)
  // Anchor at local noon before setting the date so midnight DST transitions never shift the day.
  anchor.setHours(12, 0, 0, 0)
  anchor.setFullYear(Number(match[1]), Number(match[2]) - 1, Number(match[3]))
  return format(addMonths(anchor, offset), 'yyyy-MM-dd')
}
function open(item: Appointment, clickedDay?: string) {
  selected.value = item
  const fallbackKey = isoDayInZone(item.start, zone.value) || dayKey(new Date(item.start))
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
  const candidateZone = zone.value || Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
  const safeZone = validZone(candidateZone) ? candidateZone : 'UTC'
  const valid = visible.value
    .filter((item) => Date.parse(item.end) > Date.parse(item.start))
    .map((item) => {
      const rawId = item.id.replace(/^course-/, '')
      const safeId = z.uuid().safeParse(rawId).success ? rawId : crypto.randomUUID()
      const eventZone = item.event?.time_zone
      return {
        id: safeId,
        kind: (item.personal ? 'private' : 'assignment') as 'private' | 'assignment',
        title: item.title || 'Termin',
        starts_at: item.start,
        ends_at: item.end,
        time_zone: eventZone && validZone(eventZone) ? eventZone : safeZone,
      }
    })
  if (!valid.length) return
  try {
    const ics = calendarFile(valid, shared.value ? 'Kurse & Veranstaltungen' : 'Meine Termine')
    const fileName = shared.value ? 'kalender-kurse.ics' : 'kalender-termine.ics'
    saveBlob(new Blob([ics], { type: 'text/calendar;charset=utf-8' }), fileName)
  } catch {
    toast.add({
      title: 'Export fehlgeschlagen',
      description: 'Die sichtbaren Termine konnten nicht als ICS-Datei exportiert werden.',
      color: 'error',
    })
  }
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
    invalidateDomainQueries('agenda', 'dashboard')
    selected.value = undefined
    saved.value = true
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
    navigate(shiftIsoDayByMonths(day.value, n))
    return
  }
  navigate(dayKey(n ? localDay(first.value, 7 * n) : new Date()))
}
watch([range, shared, actorId], ([, nextShared, nextUser], prev) => {
  search.value = ''
  editor.value = undefined
  actionError.value = ''
  selected.value = undefined
  if (prev && (nextShared !== prev[1] || nextUser !== prev[2])) categoryFilter.value = 'all'
  if (prev && nextUser !== prev[2]) saved.value = false
})
let cancelIdlePrefetch: (() => void) | undefined
function clearIdlePrefetch() {
  cancelIdlePrefetch?.()
  cancelIdlePrefetch = undefined
}
let lastDeniedKeys: QueryKey[] = []
function cleanupStaleDeniedKeys(activeKeys?: Set<string>) {
  const remaining: QueryKey[] = []
  for (const key of lastDeniedKeys) {
    if (activeKeys?.has(JSON.stringify(key))) {
      remaining.push(key)
    } else {
      removeAgendaBucket(key)
    }
  }
  lastDeniedKeys = remaining
}
function prefetchMonths(
  actor: string,
  targetScope: AgendaScope,
  currentZone: string,
  months: readonly string[],
) {
  if (!client) return
  const currentPermKey = permKey.value
  const sources = agendaSourceNames(targetScope)
  for (const targetMonth of months) {
    let bounds: { start: Date; end: Date }
    try {
      bounds = monthWindowBounds(targetMonth, currentZone)
    } catch {
      continue
    }
    for (const source of sources) {
      const queryKey = agendaBucketQueryKey(
        actor,
        currentPermKey,
        targetScope,
        targetMonth,
        source,
        currentZone,
      )
      void portalQueryClient
        .prefetchQuery({
          queryKey,
          staleTime: AGENDA_FRESH_TTL_MS,
          gcTime: AGENDA_FRESH_TTL_MS + AGENDA_STALE_WINDOW_MS,
          retry: false,
          queryFn: async ({ signal }): Promise<Appointment[]> => {
            const rows = await sourceLoader(actor, source, bounds.start, bounds.end)(signal)
            return sliceAppointmentsToRange(rows, bounds.start, bounds.end)
          },
        })
        .catch(() => {
          // Intent and idle prefetches fail silently and never interrupt the active view.
        })
    }
  }
}
function scheduleAdjacentPrefetch(
  actor: string,
  targetScope: AgendaScope,
  currentZone: string,
  months: readonly string[],
) {
  if (props.compact || typeof window === 'undefined' || !months.length) return
  clearIdlePrefetch()
  const neighbors = new Set<string>()
  const [prevOfFirst] = adjacentMonths(months[0]!)
  const [, nextOfLast] = adjacentMonths(months.at(-1)!)
  neighbors.add(prevOfFirst)
  neighbors.add(nextOfLast)
  for (const current of months) neighbors.delete(current)
  if (!neighbors.size) return
  const runPrefetch = () => {
    cancelIdlePrefetch = undefined
    if (
      !authenticated.value ||
      session.value?.user.id !== actor ||
      scope.value !== targetScope ||
      zone.value !== currentZone
    ) {
      return
    }
    prefetchMonths(actor, targetScope, currentZone, [...neighbors])
  }
  if (typeof window.requestIdleCallback === 'function') {
    const handle = window.requestIdleCallback(runPrefetch, { timeout: 1500 })
    cancelIdlePrefetch = () => window.cancelIdleCallback(handle)
  } else {
    const timer = window.setTimeout(runPrefetch, 600)
    cancelIdlePrefetch = () => window.clearTimeout(timer)
  }
}
function prefetchStep(offset: number) {
  if (props.compact || !actorId.value || !client || !offset) return
  const targets = monthly.value
    ? [shiftIsoDayByMonths(day.value, offset).slice(0, 7)]
    : monthsForDayRange(
        dayKey(localDay(first.value, 7 * offset)),
        dayKey(localDay(first.value, 7 * offset + 6)),
      )
  prefetchMonths(actorId.value, scope.value, zone.value, targets)
}
watch(
  () => [agendaViewState.value.allDenied, items.value.length] as const,
  ([allDenied, count]) => {
    if (allDenied && !count) selected.value = undefined
  },
)
watch(
  [
    () => agendaViewState.value.deniedKeys,
    () => bucketTasks.value.map((t) => JSON.stringify(t.queryKey)).join('|'),
  ],
  ([nextDenied]) => {
    const activeSet = new Set(bucketTasks.value.map((task) => JSON.stringify(task.queryKey)))
    cleanupStaleDeniedKeys(activeSet)
    const merged = new Map<string, QueryKey>()
    for (const key of lastDeniedKeys) merged.set(JSON.stringify(key), key)
    for (const key of nextDenied) merged.set(JSON.stringify(key), key)
    lastDeniedKeys = [...merged.values()]
  },
)
watch(
  [
    () => agendaViewState.value.allSettled,
    () => agendaViewState.value.hasFailures,
    actorId,
    scope,
    zone,
    () => visibleMonths.value.join(','),
  ],
  ([settled, hasFailures, actor, currentScope, currentZone]) => {
    if (!settled || hasFailures || !actor || !client) {
      clearIdlePrefetch()
      return
    }
    scheduleAdjacentPrefetch(actor, currentScope, currentZone, visibleMonths.value)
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
          @prefetch="prefetchStep"
          @jump="navigate"
          @update:shared="navigate(day, $event, '')"
          @create="edit()"
        />
        <AgendaSearchBar
          v-model:search="search"
          v-model:category="categoryFilter"
          :monthly="monthly"
          :shared="shared"
          :loading="status === 'loading' || hydrating"
          :has-run-filter="!!run"
          :can-plan-course="shared && permissions.includes('courses.manage')"
          :create-course-href="createCourse"
          @refresh="refetchActive"
          @clear-run="navigate(day, true, '')"
        >
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="shrink-0 rounded-full"
            :disabled="!visible.length"
            @click="exportVisibleIcs"
          >
            .ics exportieren
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            icon="i-lucide-calendar-clock"
            class="shrink-0 rounded-full"
            @click="availabilityOpen = true"
          >
            Verfügbarkeit &amp; Team
          </UButton>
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
        <UAlert
          v-if="saved"
          color="success"
          variant="subtle"
          role="status"
          description="Kalender aktualisiert."
        />
        <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :description="actionError" />
      </div>
      <AgendaResults
        :status="status"
        :hydrating="hydrating"
        :message="message"
        :warning="loadWarning"
        :warning-can-retry="loadWarningCanRetry"
        :monthly="monthly"
        :compact="props.compact"
        :hide-list="dayPanelOpen"
        :can-open-orders="canOpenOrders"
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
        @retry="refetchActive"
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
      :can-open-orders="canOpenOrders"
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
          @changed="toolsChanged"
        />
      </template>
    </UModal>
  </div>
</template>
