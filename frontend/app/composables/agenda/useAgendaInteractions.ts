import { onMounted, onUnmounted, ref, shallowRef, type ComputedRef, type Ref } from 'vue'
import { useToast } from '#imports'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { calendarDate, dayKey, localDay, type Appointment } from '~/lib/agenda'
import {
  appointmentDraft,
  appointmentFailure,
  appointmentOperation,
  saveAppointment,
} from '~/lib/agenda-command'
import {
  exportAppointmentIcs,
  exportVisibleAppointmentsIcs,
  isoDayInZone,
  shiftIsoDayByMonths,
} from '~/lib/agenda-ics'
import { invalidateDomainQueries } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'

export function useAgendaInteractions(opts: {
  compact: () => boolean
  zone: Ref<string>
  day: ComputedRef<string>
  first: ComputedRef<Date>
  monthly: ComputedRef<boolean>
  shared: ComputedRef<boolean>
  activeDay: ComputedRef<string>
  activeDate: ComputedRef<Date>
  visible: ComputedRef<Appointment[]>
  monthRows: ComputedRef<Map<string, Appointment[]>>
  search: Ref<string>
  availabilityOpen: Ref<boolean>
  navigate: (value: string, courses?: boolean, focus?: string) => void
}) {
  const client = usePortal()
  const { session } = usePortalAuth()
  const toast = useToast()

  const editor = shallowRef<{ item?: Appointment }>()
  const saved = ref(false)
  const actionBusy = ref(false)
  const actionError = ref('')
  const selected = shallowRef<Appointment>()
  const desktopQuery = typeof window === 'undefined' ? undefined : window.matchMedia('(min-width: 80rem)')
  const isDesktop = ref(Boolean(desktopQuery?.matches))
  let actionController: AbortController | undefined

  function move(n: number) {
    const baseDay = opts.activeDay.value || opts.day.value
    const baseDate = opts.activeDate.value ?? opts.first.value
    opts.navigate(
      opts.monthly.value && n
        ? shiftIsoDayByMonths(baseDay, n)
        : dayKey(n ? localDay(baseDate, 7 * n) : new Date()),
    )
  }

  function onViewportResize() {
    isDesktop.value = Boolean(desktopQuery?.matches)
  }

  function onCalendarKeydown(event: KeyboardEvent) {
    if (
      opts.compact() ||
      editor.value ||
      opts.availabilityOpen.value ||
      event.defaultPrevented ||
      event.metaKey ||
      event.ctrlKey ||
      event.altKey
    ) {
      return
    }
    if (
      event.target instanceof Element &&
      event.target.closest(
        'input, textarea, select, [contenteditable="true"], [role="dialog"], [role="textbox"], [role="combobox"], [role="menu"], [role="listbox"]',
      )
    ) {
      return
    }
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

  function edit(item?: Appointment) {
    selected.value = undefined
    editor.value = { item }
    saved.value = false
    actionError.value = ''
  }

  function completed(dateStr: string) {
    invalidateDomainQueries('agenda', 'dashboard')
    editor.value = undefined
    saved.value = true
    actionError.value = ''
    opts.search.value = ''
    if (opts.shared.value || (dateStr && dateStr !== opts.day.value)) {
      opts.navigate(dateStr || opts.day.value, false, '')
    }
  }

  function toolsChanged() {
    invalidateDomainQueries('agenda', 'dashboard')
  }

  function open(item: Appointment, clickedDay?: string) {
    selected.value = item
    const key =
      clickedDay && calendarDate(clickedDay)
        ? clickedDay
        : isoDayInZone(item.start, opts.zone.value) || dayKey(new Date(item.start))
    if (opts.monthly.value && key !== opts.activeDay.value && calendarDate(key)) opts.navigate(key)
  }

  function selectDay(key: string) {
    selected.value = undefined
    opts.navigate(key)
    const only = opts.monthRows.value.get(key)
    if (only?.length === 1) selected.value = only[0]
  }

  function saveEvent(target?: Appointment) {
    const item = target ?? selected.value
    if (item) exportAppointmentIcs(item, opts.zone.value)
  }

  function exportVisibleIcs() {
    try {
      exportVisibleAppointmentsIcs(opts.visible.value, opts.zone.value, opts.shared.value)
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
      const draft = appointmentDraft(opts.activeDate.value, item)
      const op =
        mode === 'delete'
          ? appointmentOperation(current.user.id, draft, item, true)
          : appointmentOperation(current.user.id, { ...draft, title: `${item.title} (Kopie)`.slice(0, 200) })
      await saveAppointment(client, current, op, safeRandomUuid(), controller.signal)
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

  return {
    editor,
    saved,
    actionBusy,
    actionError,
    selected,
    isDesktop,
    move,
    edit,
    completed,
    toolsChanged,
    open,
    selectDay,
    saveEvent,
    exportVisibleIcs,
    runPersonalAction,
  }
}
