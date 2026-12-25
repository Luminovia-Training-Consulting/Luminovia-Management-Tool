import { computed, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import { zonedInstant } from '../../../shared/courses/dates'
import {
  addCalendarDays,
  parseCivilDate,
  parseIsoOffsetEpochMs,
  startOfLocalDayEpochMs,
  validZone,
  zonedWallClockToFirstEpochMs,
} from '../../../shared/courses/instants'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  readMyAvailability,
  readSharedAvailability,
  removeAvailability,
  saveAvailability,
  summarizeAvailability,
  type AvailabilityEntry,
  type AvailabilityKind,
  type SharedAvailabilityEntry,
} from '~/lib/availability'
import { downloadCsv } from '~/lib/csv-export'
import { deCollator, formatDateTimeDe, getDateTimeFormatter, getNumberFormatter } from '~/lib/format-cache'
import { accessDenied } from '~/lib/scoped-rpc'
import { selectItem } from '~/lib/select-items'

export type AvailabilityLoadState = 'loading' | 'ready' | 'empty' | 'denied' | 'unavailable'
export type AvailabilityKindFilter = 'all' | AvailabilityKind
export type AvailabilityVisibilityFilter = 'all' | 'shared' | 'private'
export type AvailabilityMineFilterKey = 'search' | 'kind' | 'visibility'
export type AvailabilityTeamFilterKey = 'search' | 'kind'

export interface UseAgendaAvailabilityOptions {
  getFrom: () => Date
  getTo: () => Date
  getZone: () => string
  onChanged: () => void
}

const MAX_SHARED_DAYS = 90
const DAY_MS = 86_400_000

const hourFormatter = getNumberFormatter('de-DE', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 1,
})

export function formatHours(hours: number): string {
  return `${hourFormatter.format(hours)} Std.`
}

function isoDateInZone(value: Date, zone: string): string {
  const safeZone = validZone(zone) ? zone : 'UTC'
  const ms = value.getTime()
  if (!Number.isFinite(ms)) return ''
  const parts = getDateTimeFormatter('en-US', {
    timeZone: safeZone,
    calendar: 'iso8601',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(ms)
  let year = ''
  let month = ''
  let day = ''
  for (const part of parts) {
    if (part.type === 'year') year = part.value
    else if (part.type === 'month') month = part.value
    else if (part.type === 'day') day = part.value
  }
  return `${year.padStart(4, '0')}-${month}-${day}`
}

function inclusiveEndDateInZone(from: Date, to: Date, zone: string): string {
  const fromMs = from.getTime()
  const toMs = to.getTime()
  if (!Number.isFinite(toMs)) return ''
  // options.getTo() is an exclusive upper bound (00:00 of the day after the last visible day).
  const adjusted = Number.isFinite(fromMs) && toMs > fromMs ? new Date(toMs - 1) : to
  return isoDateInZone(adjusted, zone)
}

function isoToLocalInput(iso: string, zone: string): string {
  const safeZone = zone || 'UTC'
  if (!validZone(safeZone)) return ''
  const trimmed = iso.trim()
  const ms =
    parseIsoOffsetEpochMs(trimmed) ??
    (/[zZ]|[+-]\d{2}:\d{2}$/.test(trimmed) ? Number.NaN : Date.parse(trimmed))
  if (!Number.isFinite(ms)) return ''
  const parts = getDateTimeFormatter('en-US', {
    timeZone: safeZone,
    calendar: 'iso8601',
    hourCycle: 'h23',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  }).formatToParts(ms)
  let year = ''
  let month = ''
  let day = ''
  let hour = ''
  let minute = ''
  for (const part of parts) {
    if (part.type === 'year') year = part.value
    else if (part.type === 'month') month = part.value
    else if (part.type === 'day') day = part.value
    else if (part.type === 'hour') hour = part.value
    else if (part.type === 'minute') minute = part.value
  }
  return `${year.padStart(4, '0')}-${month}-${day}T${hour === '24' ? '00' : hour}:${minute}`
}

type ParsedLocalInput = { ok: true; iso: string; ms: number } | { ok: false; reason: 'invalid' | 'ambiguous' }

function localInputToIso(
  value: string,
  zone: string,
  original?: { iso: string; input: string; zone: string } | null,
): ParsedLocalInput {
  const trimmed = value.trim()
  if (!trimmed || !validZone(zone)) return { ok: false, reason: 'invalid' }
  if (original && original.zone === zone && trimmed === original.input && original.iso) {
    const origMs =
      parseIsoOffsetEpochMs(original.iso) ??
      (/[zZ]|[+-]\d{2}:\d{2}$/.test(original.iso) ? Number.NaN : Date.parse(original.iso))
    if (Number.isFinite(origMs)) return { ok: true, iso: original.iso, ms: origMs }
  }
  const offsetMs = parseIsoOffsetEpochMs(trimmed)
  if (offsetMs !== null) return { ok: true, iso: new Date(offsetMs).toISOString(), ms: offsetMs }
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,3}))?)?$/.exec(trimmed)
  if (!match) return { ok: false, reason: 'invalid' }
  const datePart = `${match[1]}-${match[2]}-${match[3]}`
  const hour = Number(match[4])
  const minute = Number(match[5])
  const second = match[6] ? Number(match[6]) : 0
  const fracMs = match[7] ? Number(match[7].padEnd(3, '0')) : 0
  if (!parseCivilDate(datePart) || hour > 23 || minute > 59 || second > 59) {
    return { ok: false, reason: 'invalid' }
  }
  const minuteIso = zonedInstant(`${datePart}T${match[4]}:${match[5]}`, zone)
  if (minuteIso === null) return { ok: false, reason: 'ambiguous' }
  const totalMs = Date.parse(minuteIso) + second * 1000 + fracMs
  if (!Number.isFinite(totalMs)) return { ok: false, reason: 'invalid' }
  return { ok: true, iso: new Date(totalMs).toISOString(), ms: totalMs }
}

function defaultStartEnd(base: Date, zone: string): { starts_at: string; ends_at: string } {
  const safeZone = validZone(zone) ? zone : 'UTC'
  const date = isoDateInZone(Number.isFinite(base.getTime()) ? base : new Date(), safeZone)
  return {
    starts_at: `${date}T09:00`,
    ends_at: `${date}T17:00`,
  }
}

function isAbortError(reason: unknown, signal: AbortSignal): boolean {
  return signal.aborted || (reason instanceof DOMException && reason.name === 'AbortError')
}

function describeError(reason: unknown, action: 'load' | 'save' | 'remove'): string {
  if (reason instanceof Error) {
    if (reason.message === 'invalid_window') {
      return 'Der gewählte Zeitraum ist ungültig oder überschreitet das zulässige Limit.'
    }
    if (reason.message === 'invalid_time') {
      return 'Bitte prüfe Start- und Endzeit. Die Endzeit muss nach der Startzeit liegen.'
    }
    if (reason.message === 'availability_overlap') {
      return 'Der Zeitraum überschneidet sich mit einer bestätigten Buchung. Blockierte Zeiten dürfen keine bestätigten Einsätze überlagern.'
    }
    if (reason.message === 'stale') {
      return 'Dieser Eintrag wurde zwischenzeitlich geändert. Bitte lade die Liste neu.'
    }
  }
  const meta = typeof reason === 'object' && reason !== null ? (reason as Record<string, unknown>) : {}
  const code = typeof meta.code === 'string' ? meta.code : ''
  const status = typeof meta.status === 'number' ? meta.status : undefined
  const message = typeof meta.message === 'string' ? meta.message : ''
  if (code === 'availability_overlap' || message.includes('availability_overlap') || code === '23P01') {
    return 'Der Zeitraum überschneidet sich mit einer bestätigten Buchung. Blockierte Zeiten dürfen keine bestätigten Einsätze überlagern.'
  }
  if (
    status === 409 ||
    code === '409' ||
    code === 'PT409' ||
    code === '40001' ||
    code === 'stale' ||
    code === 'conflict' ||
    message.includes('stale')
  ) {
    return action === 'save'
      ? 'Konflikt: Der Eintrag wurde zwischenzeitlich geändert oder die blockierte Zeit überschneidet sich mit einer bestätigten Buchung. Bitte aktualisiere die Liste.'
      : 'Konflikt: Dieser Eintrag wurde zwischenzeitlich geändert. Bitte lade die Liste neu.'
  }
  if (accessDenied(reason)) {
    return 'Du hast keine Berechtigung für diese Aktion.'
  }
  if (status === 400 || code === '22P02' || code === 'PT400') {
    return 'Ungültige Eingaben. Bitte prüfe Zeitraum, Zeitzone und Notiz.'
  }
  if (action === 'load') return 'Verfügbarkeiten konnten nicht geladen werden.'
  if (action === 'remove') return 'Verfügbarkeit konnte nicht gelöscht werden.'
  return 'Verfügbarkeit konnte nicht gespeichert werden.'
}

/** Manages personal availability CRUD, bulk actions, filtering, CSV export, and shared team reads. */
export function useAgendaAvailability(options: UseAgendaAvailabilityOptions) {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()

  const canViewTeam = computed(
    () => permissions.value.includes('jobs.manage') || permissions.value.includes('courses.manage'),
  )

  const tabItems = computed(() => {
    const items: Array<{ value: string; slot: 'mine' | 'team'; label: string }> = [
      { value: 'mine', slot: 'mine', label: 'Meine Verfügbarkeiten' },
    ]
    if (canViewTeam.value) {
      items.push({ value: 'team', slot: 'team', label: 'Team-Übersicht' })
    }
    return items
  })

  const activeTab = ref('mine')
  watch(canViewTeam, (allowed) => {
    if (!allowed && activeTab.value === 'team') activeTab.value = 'mine'
  })

  const zones = computed(() => [
    ...new Set([
      options.getZone() || 'UTC',
      Intl.DateTimeFormat().resolvedOptions().timeZone,
      'UTC',
      ...Intl.supportedValuesOf('timeZone'),
    ]),
  ])
  const zoneItems = computed(() => zones.value.map((name) => selectItem(name, name)))

  // --- Mine tab state ---
  const myEntries = shallowRef<AvailabilityEntry[]>([])
  const myLoadState = ref<AvailabilityLoadState>('loading')
  const myRefreshing = ref(false)
  const myNotice = ref('')
  const myError = ref('')
  const myBusy = ref(false)
  const mineSearch = ref('')
  const mineKindFilter = ref<AvailabilityKindFilter>('all')
  const mineVisibilityFilter = ref<AvailabilityVisibilityFilter>('all')
  const confirmDeleteId = ref('')
  const bulkSelectMode = ref(false)
  const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
  const bulkDeleteConfirm = ref(false)
  let mineController: AbortController | null = null
  let writeController: AbortController | null = null

  const selectedEntries = computed(() =>
    sortedMyEntries.value.filter((entry) => selectedIds.value.has(entry.id)),
  )
  watch(bulkSelectMode, (enabled) => {
    if (!enabled) {
      selectedIds.value = new Set()
      bulkDeleteConfirm.value = false
    }
  })

  function toggleSelectEntry(id: string) {
    const next = new Set(selectedIds.value)
    if (next.has(id)) {
      next.delete(id)
    } else if (sortedMyEntries.value.some((entry) => entry.id === id)) {
      next.add(id)
    } else {
      return
    }
    selectedIds.value = next
    bulkDeleteConfirm.value = false
  }

  function selectAllEntries() {
    selectedIds.value = new Set(sortedMyEntries.value.map((entry) => entry.id))
    bulkDeleteConfirm.value = false
  }

  function clearSelectedEntries() {
    selectedIds.value = new Set()
    bulkDeleteConfirm.value = false
  }

  async function bulkUpdateSelectedEntries(
    patch: Partial<{ share_with_management: boolean; kind: AvailabilityKind }>,
    successVerb: string,
  ) {
    if (myBusy.value || !selectedEntries.value.length) return
    const activeClient = client
    const activeSession = session.value
    if (!activeClient || !activeSession) {
      myError.value = 'Bitte melde dich erneut an.'
      return
    }
    const targets = selectedEntries.value.filter((entry) => {
      if (
        patch.share_with_management !== undefined &&
        entry.share_with_management !== patch.share_with_management
      ) {
        return true
      }
      if (patch.kind !== undefined && entry.kind !== patch.kind) return true
      return false
    })
    if (!targets.length) return
    writeController?.abort()
    const controller = new AbortController()
    writeController = controller
    myBusy.value = true
    myError.value = ''
    myNotice.value = ''
    let ok = 0
    let failed = 0
    try {
      for (const entry of targets) {
        if (controller.signal.aborted) return
        try {
          await saveAvailability(
            { client: activeClient, session: activeSession, signal: controller.signal },
            {
              id: entry.id,
              version: entry.version,
              kind: patch.kind ?? entry.kind,
              starts_at: entry.starts_at,
              ends_at: entry.ends_at,
              time_zone: entry.time_zone,
              notes: entry.notes,
              share_with_management: patch.share_with_management ?? entry.share_with_management,
            },
          )
          ok++
        } catch (reason) {
          if (isAbortError(reason, controller.signal)) return
          failed++
        }
      }
      if (controller.signal.aborted) return
      selectedIds.value = new Set()
      if (failed === 0) {
        myNotice.value = `${ok} ${ok === 1 ? 'Eintrag' : 'Einträge'} ${successVerb}.`
        bulkSelectMode.value = false
      } else {
        myError.value = `${ok} aktualisiert, ${failed} fehlgeschlagen. Bitte aktualisiere die Liste.`
      }
      options.onChanged()
      await loadMine(true)
      if (canViewTeam.value && (activeTab.value === 'team' || teamLoaded.value)) {
        await loadTeam(true)
      }
    } finally {
      if (writeController === controller) myBusy.value = false
    }
  }

  async function deleteSelectedEntries() {
    if (myBusy.value || !selectedEntries.value.length) return
    const activeClient = client
    const activeSession = session.value
    if (!activeClient || !activeSession) {
      myError.value = 'Bitte melde dich erneut an.'
      return
    }
    const targets = [...selectedEntries.value]
    writeController?.abort()
    const controller = new AbortController()
    writeController = controller
    myBusy.value = true
    myError.value = ''
    myNotice.value = ''
    let removed = 0
    let failed = 0
    try {
      for (const entry of targets) {
        if (controller.signal.aborted) return
        try {
          await removeAvailability(
            { client: activeClient, session: activeSession, signal: controller.signal },
            entry.id,
            entry.version,
          )
          if (form.id === entry.id) resetForm()
          removed++
        } catch (reason) {
          if (isAbortError(reason, controller.signal)) return
          failed++
        }
      }
      if (controller.signal.aborted) return
      selectedIds.value = new Set()
      bulkDeleteConfirm.value = false
      if (failed === 0) {
        myNotice.value = `${removed} ${removed === 1 ? 'Verfügbarkeit' : 'Verfügbarkeiten'} gelöscht.`
        bulkSelectMode.value = false
      } else {
        myError.value = `${removed} gelöscht, ${failed} fehlgeschlagen. Bitte aktualisiere die Liste.`
      }
      options.onChanged()
      await loadMine(true)
      if (canViewTeam.value && (activeTab.value === 'team' || teamLoaded.value)) {
        await loadTeam(true)
      }
    } finally {
      if (writeController === controller) myBusy.value = false
    }
  }

  function exportMyCsv(onlySelected = false) {
    const source = onlySelected ? selectedEntries.value : sortedMyEntries.value
    if (!source.length) return
    const zone = options.getZone()
    const rows: (string | number)[][] = source.map((entry) => [
      entry.kind === 'available' ? 'Verfügbar' : 'Blockiert',
      entry.share_with_management ? 'Freigegeben' : 'Privat',
      formatDateTimeDe(entry.starts_at, zone),
      formatDateTimeDe(entry.ends_at, zone),
      entry.time_zone,
      entry.notes,
    ])
    downloadCsv(
      onlySelected ? 'luminovia-meine-verfuegbarkeit-auswahl.csv' : 'luminovia-meine-verfuegbarkeit.csv',
      ['Status', 'Sichtbarkeit', 'Beginn', 'Ende', 'Zeitzone', 'Notiz'],
      rows,
    )
  }

  function exportTeamCsv() {
    const zone = options.getZone()
    const rows: (string | number)[][] = []
    for (const group of groupedTeam.value) {
      for (const entry of group.entries) {
        rows.push([
          group.displayName,
          entry.kind === 'available' ? 'Verfügbar' : 'Blockiert',
          formatDateTimeDe(entry.starts_at, zone),
          formatDateTimeDe(entry.ends_at, zone),
          entry.time_zone,
        ])
      }
    }
    downloadCsv('luminovia-team-verfuegbarkeit.csv', ['Dozent', 'Status', 'Beginn', 'Ende', 'Zeitzone'], rows)
  }

  const initialWindow = defaultStartEnd(options.getFrom(), options.getZone())
  const form = reactive({
    id: '',
    version: 0,
    kind: 'available' as AvailabilityKind,
    starts_at: initialWindow.starts_at,
    ends_at: initialWindow.ends_at,
    time_zone: options.getZone() || 'UTC',
    notes: '',
    share_with_management: false,
  })

  const isEditing = computed(() => form.id.length > 0)
  const summary = computed(() => summarizeAvailability(myEntries.value))
  const sortedMyEntries = computed(() => {
    const needle = mineSearch.value.trim().toLocaleLowerCase('de-DE')
    const kindFilter = mineKindFilter.value
    const visFilter = mineVisibilityFilter.value
    return myEntries.value
      .filter((entry) => {
        if (kindFilter !== 'all' && entry.kind !== kindFilter) return false
        if (visFilter === 'shared' && !entry.share_with_management) return false
        if (visFilter === 'private' && entry.share_with_management) return false
        if (needle) {
          const hay = `${entry.notes} ${entry.time_zone}`.toLocaleLowerCase('de-DE')
          if (!hay.includes(needle)) return false
        }
        return true
      })
      .sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at))
  })
  watch(sortedMyEntries, (visible) => {
    if (!selectedIds.value.size) return
    const visibleIds = new Set(visible.map((entry) => entry.id))
    let stale = false
    for (const id of selectedIds.value) {
      if (!visibleIds.has(id)) {
        stale = true
        break
      }
    }
    if (!stale) return
    const next = new Set<string>()
    for (const id of selectedIds.value) {
      if (visibleIds.has(id)) next.add(id)
    }
    selectedIds.value = next
    bulkDeleteConfirm.value = false
  })
  const mineActiveFilters = computed(() => {
    const pills: Array<{ key: AvailabilityMineFilterKey; label: string }> = []
    if (mineSearch.value.trim()) pills.push({ key: 'search', label: `Suche: „${mineSearch.value.trim()}“` })
    if (mineKindFilter.value !== 'all') {
      pills.push({
        key: 'kind',
        label: `Art: ${mineKindFilter.value === 'available' ? 'Verfügbar' : 'Blockiert'}`,
      })
    }
    if (mineVisibilityFilter.value !== 'all') {
      pills.push({
        key: 'visibility',
        label: `Sichtbarkeit: ${mineVisibilityFilter.value === 'shared' ? 'Freigegeben' : 'Privat'}`,
      })
    }
    return pills
  })

  function clearMineFilter(key: AvailabilityMineFilterKey) {
    if (key === 'search') mineSearch.value = ''
    else if (key === 'kind') mineKindFilter.value = 'all'
    else mineVisibilityFilter.value = 'all'
  }

  function resetMineFilters() {
    mineSearch.value = ''
    mineKindFilter.value = 'all'
    mineVisibilityFilter.value = 'all'
  }

  const selectedUnshared = computed(() =>
    selectedEntries.value.filter((entry) => !entry.share_with_management),
  )
  const selectedShared = computed(() => selectedEntries.value.filter((entry) => entry.share_with_management))
  const selectedAvailable = computed(() =>
    selectedEntries.value.filter((entry) => entry.kind === 'available'),
  )
  const selectedUnavailable = computed(() =>
    selectedEntries.value.filter((entry) => entry.kind === 'unavailable'),
  )

  let editingOriginal: {
    id: string
    starts_at: string
    ends_at: string
    time_zone: string
    startInput: string
    endInput: string
  } | null = null

  function resetForm() {
    const zone = options.getZone()
    const window = defaultStartEnd(options.getFrom(), zone)
    editingOriginal = null
    form.id = ''
    form.version = 0
    form.kind = 'available'
    form.starts_at = window.starts_at
    form.ends_at = window.ends_at
    form.time_zone = zone || 'UTC'
    form.notes = ''
    form.share_with_management = false
  }

  function startEdit(entry: AvailabilityEntry) {
    myError.value = ''
    myNotice.value = ''
    confirmDeleteId.value = ''
    const startInput = isoToLocalInput(entry.starts_at, entry.time_zone)
    const endInput = isoToLocalInput(entry.ends_at, entry.time_zone)
    editingOriginal = {
      id: entry.id,
      starts_at: entry.starts_at,
      ends_at: entry.ends_at,
      time_zone: entry.time_zone,
      startInput,
      endInput,
    }
    form.id = entry.id
    form.version = entry.version
    form.kind = entry.kind
    form.starts_at = startInput
    form.ends_at = endInput
    form.time_zone = entry.time_zone
    form.notes = entry.notes
    form.share_with_management = entry.share_with_management
  }

  function cancelEdit() {
    myError.value = ''
    resetForm()
  }

  async function loadMine(force = false) {
    mineController?.abort()
    const activeClient = client
    const activeSession = session.value
    if (!activeClient || !activeSession) {
      myEntries.value = []
      myRefreshing.value = false
      myLoadState.value = 'denied'
      return
    }
    const controller = new AbortController()
    mineController = controller
    const hasStale = myEntries.value.length > 0
    if (hasStale) {
      myRefreshing.value = true
    } else {
      myLoadState.value = 'loading'
    }
    myError.value = ''
    try {
      const items = await readMyAvailability(
        { client: activeClient, session: activeSession, signal: controller.signal },
        options.getFrom().toISOString(),
        options.getTo().toISOString(),
        force,
      )
      if (controller.signal.aborted) return
      myEntries.value = items
      myLoadState.value = items.length ? 'ready' : 'empty'
    } catch (reason) {
      if (isAbortError(reason, controller.signal)) return
      if (!hasStale || accessDenied(reason)) {
        myEntries.value = []
        myLoadState.value = accessDenied(reason) ? 'denied' : 'unavailable'
      }
      myError.value = describeError(reason, 'load')
    } finally {
      if (mineController === controller) myRefreshing.value = false
    }
  }

  async function submitEntry() {
    if (myBusy.value) return
    myError.value = ''
    myNotice.value = ''
    const activeClient = client
    const activeSession = session.value
    if (!activeClient || !activeSession) {
      myError.value = 'Bitte melde dich erneut an.'
      return
    }
    const originalMatch = editingOriginal && editingOriginal.id === form.id ? editingOriginal : null
    const startDt = localInputToIso(
      form.starts_at,
      form.time_zone,
      originalMatch
        ? {
            iso: originalMatch.starts_at,
            input: originalMatch.startInput,
            zone: originalMatch.time_zone,
          }
        : null,
    )
    const endDt = localInputToIso(
      form.ends_at,
      form.time_zone,
      originalMatch
        ? {
            iso: originalMatch.ends_at,
            input: originalMatch.endInput,
            zone: originalMatch.time_zone,
          }
        : null,
    )
    if (!startDt.ok || !endDt.ok) {
      const hasAmbiguous =
        (!startDt.ok && startDt.reason === 'ambiguous') || (!endDt.ok && endDt.reason === 'ambiguous')
      myError.value = hasAmbiguous
        ? 'Die angegebene Uhrzeit ist wegen der Zeitumstellung nicht eindeutig oder existiert nicht. Bitte wähle eine eindeutige Ortszeit.'
        : 'Bitte gib gültige Start- und Endzeiten sowie eine gültige Zeitzone an.'
      return
    }
    const startsIso = startDt.iso
    const endsIso = endDt.iso
    if (endDt.ms <= startDt.ms) {
      myError.value = 'Die Endzeit muss nach der Startzeit liegen.'
      return
    }
    if ([...form.notes].length > 2000) {
      myError.value = 'Die Notiz darf maximal 2.000 Zeichen lang sein.'
      return
    }

    writeController?.abort()
    const controller = new AbortController()
    writeController = controller
    myBusy.value = true
    try {
      await saveAvailability(
        { client: activeClient, session: activeSession, signal: controller.signal },
        {
          id: form.id,
          version: form.version,
          kind: form.kind,
          starts_at: startsIso,
          ends_at: endsIso,
          time_zone: form.time_zone,
          notes: form.notes,
          share_with_management: form.share_with_management,
        },
      )
      if (controller.signal.aborted) return
      const wasEdit = isEditing.value
      resetForm()
      myNotice.value = wasEdit ? 'Verfügbarkeit aktualisiert.' : 'Verfügbarkeit gespeichert.'
      options.onChanged()
      await loadMine(true)
      if (canViewTeam.value && (activeTab.value === 'team' || teamLoaded.value)) {
        await loadTeam(true)
      }
    } catch (reason) {
      if (isAbortError(reason, controller.signal)) return
      myError.value = describeError(reason, 'save')
    } finally {
      if (writeController === controller) {
        myBusy.value = false
      }
    }
  }

  async function deleteEntry(entry: AvailabilityEntry) {
    if (myBusy.value) return
    myError.value = ''
    myNotice.value = ''
    const activeClient = client
    const activeSession = session.value
    if (!activeClient || !activeSession) {
      myError.value = 'Bitte melde dich erneut an.'
      return
    }
    writeController?.abort()
    const controller = new AbortController()
    writeController = controller
    myBusy.value = true
    try {
      await removeAvailability(
        { client: activeClient, session: activeSession, signal: controller.signal },
        entry.id,
        entry.version,
      )
      if (controller.signal.aborted) return
      if (form.id === entry.id) resetForm()
      if (selectedIds.value.has(entry.id)) {
        const next = new Set(selectedIds.value)
        next.delete(entry.id)
        selectedIds.value = next
        bulkDeleteConfirm.value = false
      }
      confirmDeleteId.value = ''
      myNotice.value = 'Verfügbarkeit gelöscht.'
      options.onChanged()
      await loadMine(true)
      if (canViewTeam.value && (activeTab.value === 'team' || teamLoaded.value)) {
        await loadTeam(true)
      }
    } catch (reason) {
      if (isAbortError(reason, controller.signal)) return
      confirmDeleteId.value = ''
      myError.value = describeError(reason, 'remove')
    } finally {
      if (writeController === controller) {
        myBusy.value = false
      }
    }
  }

  // --- Team tab state ---
  const teamEntries = shallowRef<SharedAvailabilityEntry[]>([])
  const teamLoadState = ref<AvailabilityLoadState>('loading')
  const teamRefreshing = ref(false)
  const teamLoaded = ref(false)
  const teamError = ref('')
  const teamSearch = ref('')
  const teamKindFilter = ref<AvailabilityKindFilter>('all')
  const teamActiveFilters = computed(() => {
    const pills: Array<{ key: AvailabilityTeamFilterKey; label: string }> = []
    if (teamSearch.value.trim()) pills.push({ key: 'search', label: `Dozent: „${teamSearch.value.trim()}“` })
    if (teamKindFilter.value !== 'all') {
      pills.push({
        key: 'kind',
        label: `Status: ${teamKindFilter.value === 'available' ? 'Verfügbar' : 'Blockiert'}`,
      })
    }
    return pills
  })

  function clearTeamFilter(key: AvailabilityTeamFilterKey) {
    if (key === 'search') teamSearch.value = ''
    else teamKindFilter.value = 'all'
  }

  function resetTeamFilters() {
    teamSearch.value = ''
    teamKindFilter.value = 'all'
  }

  let teamController: AbortController | null = null

  const teamFromDate = ref(isoDateInZone(options.getFrom(), options.getZone() || 'UTC'))
  const teamToDate = ref(
    inclusiveEndDateInZone(options.getFrom(), options.getTo(), options.getZone() || 'UTC'),
  )
  const teamStart = computed(() => {
    const safeZone = options.getZone() || 'UTC'
    const ms = startOfLocalDayEpochMs(teamFromDate.value, safeZone)
    return ms !== null ? new Date(ms) : options.getFrom()
  })
  const teamRawEnd = computed(() => {
    const safeZone = options.getZone() || 'UTC'
    const parsed = parseCivilDate(teamToDate.value)
    if (!parsed) return options.getTo()
    const nextMs = startOfLocalDayEpochMs(addCalendarDays(teamToDate.value, 1), safeZone)
    if (nextMs !== null) return new Date(nextMs - 1)
    const fallbackMs = zonedWallClockToFirstEpochMs({ ...parsed, hour: 23, minute: 59, second: 59 }, safeZone)
    return fallbackMs !== null ? new Date(fallbackMs + 999) : options.getTo()
  })
  const teamRangeInvalid = computed(() => teamRawEnd.value.getTime() <= teamStart.value.getTime())
  const teamWindowClamped = computed(
    () =>
      !teamRangeInvalid.value &&
      teamRawEnd.value.getTime() - teamStart.value.getTime() > MAX_SHARED_DAYS * DAY_MS,
  )
  const teamWindowTo = computed(
    () =>
      new Date(
        Math.min(
          Math.max(teamRawEnd.value.getTime(), teamStart.value.getTime() + DAY_MS),
          teamStart.value.getTime() + MAX_SHARED_DAYS * DAY_MS,
        ),
      ),
  )

  const groupedTeam = computed(() => {
    const needle = teamSearch.value.trim().toLocaleLowerCase('de-DE')
    const kindFilter = teamKindFilter.value
    const map = new Map<string, { userId: string; displayName: string; entries: SharedAvailabilityEntry[] }>()
    for (const entry of teamEntries.value) {
      if (kindFilter !== 'all' && entry.kind !== kindFilter) continue
      if (needle && !entry.display_name.toLocaleLowerCase('de-DE').includes(needle)) continue
      let group = map.get(entry.user_id)
      if (!group) {
        group = { userId: entry.user_id, displayName: entry.display_name, entries: [] }
        map.set(entry.user_id, group)
      }
      group.entries.push(entry)
    }
    const groups = [...map.values()]
    for (const group of groups) {
      group.entries.sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at))
    }
    groups.sort((a, b) => deCollator.compare(a.displayName, b.displayName))
    return groups
  })

  const teamSummary = computed(() => {
    const lecturers = new Set<string>()
    let available = 0
    let unavailable = 0
    for (const entry of teamEntries.value) {
      lecturers.add(entry.user_id)
      if (entry.kind === 'available') available++
      else unavailable++
    }
    return { lecturers: lecturers.size, available, unavailable }
  })

  async function loadTeam(force = false) {
    teamController?.abort()
    if (!canViewTeam.value) return
    const activeClient = client
    const activeSession = session.value
    if (!activeClient || !activeSession) {
      teamEntries.value = []
      teamRefreshing.value = false
      teamLoadState.value = 'denied'
      return
    }
    if (teamRangeInvalid.value) {
      teamError.value = 'Das Enddatum muss nach dem Startdatum liegen.'
      return
    }
    const controller = new AbortController()
    teamController = controller
    const hasStale = teamEntries.value.length > 0
    if (hasStale) {
      teamRefreshing.value = true
    } else {
      teamLoadState.value = 'loading'
    }
    teamError.value = ''
    try {
      const items = await readSharedAvailability(
        { client: activeClient, session: activeSession, signal: controller.signal },
        teamStart.value.toISOString(),
        teamWindowTo.value.toISOString(),
        force,
      )
      if (controller.signal.aborted) return
      teamEntries.value = items
      teamLoaded.value = true
      teamLoadState.value = items.length ? 'ready' : 'empty'
    } catch (reason) {
      if (isAbortError(reason, controller.signal)) return
      if (!hasStale || accessDenied(reason)) {
        teamEntries.value = []
        teamLoadState.value = accessDenied(reason) ? 'denied' : 'unavailable'
      }
      teamError.value = describeError(reason, 'load')
    } finally {
      if (teamController === controller) teamRefreshing.value = false
    }
  }

  watch(
    [() => options.getFrom().getTime(), () => options.getTo().getTime(), () => session.value?.user.id ?? ''],
    ([fromMs, toMs, nextUser], oldValue) => {
      const prevUser = oldValue?.[2]
      const propChanged = !oldValue || fromMs !== oldValue[0] || toMs !== oldValue[1]
      if (propChanged) {
        const zone = options.getZone() || 'UTC'
        teamFromDate.value = isoDateInZone(options.getFrom(), zone)
        teamToDate.value = inclusiveEndDateInZone(options.getFrom(), options.getTo(), zone)
      }
      if (prevUser !== undefined && nextUser !== prevUser) {
        resetForm()
        confirmDeleteId.value = ''
        bulkSelectMode.value = false
        selectedIds.value = new Set()
        bulkDeleteConfirm.value = false
        resetMineFilters()
        resetTeamFilters()
        myEntries.value = []
        myRefreshing.value = false
        teamLoaded.value = false
        teamEntries.value = []
        teamRefreshing.value = false
      }
      void loadMine(false)
      if (canViewTeam.value && activeTab.value === 'team') {
        void loadTeam(false)
      }
    },
    { immediate: true },
  )

  watch(activeTab, (tab) => {
    if (tab === 'team' && canViewTeam.value && !teamLoaded.value) {
      void loadTeam(false)
    }
  })

  watch(
    () => session.value?.user.id ?? '',
    (userId) => {
      if (!userId) {
        mineController?.abort()
        teamController?.abort()
        writeController?.abort()
        myEntries.value = []
        myRefreshing.value = false
        teamEntries.value = []
        teamRefreshing.value = false
        teamLoaded.value = false
        resetForm()
        resetMineFilters()
        resetTeamFilters()
        confirmDeleteId.value = ''
        bulkSelectMode.value = false
        selectedIds.value = new Set()
        bulkDeleteConfirm.value = false
        myLoadState.value = 'denied'
        teamLoadState.value = 'denied'
      }
    },
  )

  onScopeDispose(() => {
    mineController?.abort()
    teamController?.abort()
    writeController?.abort()
  })

  return {
    canViewTeam,
    tabItems,
    activeTab,
    zoneItems,
    myEntries,
    myLoadState,
    myRefreshing,
    myNotice,
    myError,
    myBusy,
    mineSearch,
    mineKindFilter,
    mineVisibilityFilter,
    mineActiveFilters,
    confirmDeleteId,
    bulkSelectMode,
    selectedIds,
    bulkDeleteConfirm,
    form,
    isEditing,
    summary,
    sortedMyEntries,
    selectedUnshared,
    selectedShared,
    selectedAvailable,
    selectedUnavailable,
    toggleSelectEntry,
    selectAllEntries,
    clearSelectedEntries,
    bulkUpdateSelectedEntries,
    deleteSelectedEntries,
    exportMyCsv,
    clearMineFilter,
    resetMineFilters,
    startEdit,
    cancelEdit,
    loadMine,
    submitEntry,
    deleteEntry,
    teamEntries,
    teamLoadState,
    teamRefreshing,
    teamError,
    teamSearch,
    teamKindFilter,
    teamActiveFilters,
    teamFromDate,
    teamToDate,
    teamRangeInvalid,
    teamWindowClamped,
    teamWindowTo,
    groupedTeam,
    teamSummary,
    clearTeamFilter,
    resetTeamFilters,
    loadTeam,
    exportTeamCsv,
  }
}
