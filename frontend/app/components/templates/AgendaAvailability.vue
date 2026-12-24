<script setup lang="ts">
import { Download, Trash2, X } from 'lucide-vue-next'
import { computed, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue'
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
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Tabs, { type TabItem } from '~/components/ui/Tabs.vue'
import Textarea from '~/components/ui/Textarea.vue'

type LoadState = 'loading' | 'ready' | 'empty' | 'denied' | 'unavailable'
type TeamKindFilter = 'all' | AvailabilityKind
type MineVisibilityFilter = 'all' | 'shared' | 'private'

const MAX_SHARED_DAYS = 90
const DAY_MS = 86_400_000

const props = defineProps<{ from: Date; to: Date; zone: string }>()
const emit = defineEmits<{ changed: [] }>()

const client = usePortal()
const { session, permissions } = usePortalAuth()

const canViewTeam = computed(
  () => permissions.value.includes('jobs.manage') || permissions.value.includes('courses.manage'),
)

const tabItems = computed<TabItem[]>(() => {
  const items: TabItem[] = [{ value: 'mine', label: 'Meine Verfügbarkeiten' }]
  if (canViewTeam.value) {
    items.push({ value: 'team', label: 'Team-Übersicht' })
  }
  return items
})

const activeTab = ref('mine')
watch(canViewTeam, (allowed) => {
  if (!allowed && activeTab.value === 'team') activeTab.value = 'mine'
})

const zones = computed(() => [
  ...new Set([
    props.zone || 'UTC',
    Intl.DateTimeFormat().resolvedOptions().timeZone,
    'UTC',
    ...Intl.supportedValuesOf('timeZone'),
  ]),
])

const hourFormatter = getNumberFormatter('de-DE', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 1,
})

function formatHours(hours: number): string {
  return `${hourFormatter.format(hours)} Std.`
}

function isoDateInZone(value: Date, zone: string): string {
  const safeZone = validZone(zone) ? zone : 'UTC'
  const ms = value.getTime()
  if (!Number.isFinite(ms)) return ''
  const parts = getDateTimeFormatter('en-US', {
    timeZone: safeZone,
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
  return `${year}-${month}-${day}`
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
  return `${year}-${month}-${day}T${hour === '24' ? '00' : hour}:${minute}`
}

function localInputToIso(value: string, zone: string): { iso: string; ms: number } | null {
  const trimmed = value.trim()
  if (!trimmed || !validZone(zone)) return null
  const offsetMs = parseIsoOffsetEpochMs(trimmed)
  if (offsetMs !== null) return { iso: new Date(offsetMs).toISOString(), ms: offsetMs }
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,3}))?)?$/.exec(trimmed)
  if (!match) return null
  const ms = zonedWallClockToFirstEpochMs(
    {
      year: Number(match[1]),
      month: Number(match[2]),
      day: Number(match[3]),
      hour: Number(match[4]),
      minute: Number(match[5]),
      second: match[6] ? Number(match[6]) : 0,
    },
    zone,
  )
  if (ms === null) return null
  const totalMs = ms + (match[7] ? Number(match[7].padEnd(3, '0')) : 0)
  return { iso: new Date(totalMs).toISOString(), ms: totalMs }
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

// --- Mine tab state ---
const myEntries = shallowRef<AvailabilityEntry[]>([])
const myLoadState = ref<LoadState>('loading')
const myRefreshing = ref(false)
const myNotice = ref('')
const myError = ref('')
const myBusy = ref(false)
const mineSearch = ref('')
const mineKindFilter = ref<TeamKindFilter>('all')
const mineVisibilityFilter = ref<MineVisibilityFilter>('all')
const confirmDeleteId = ref('')
const bulkSelectMode = ref(false)
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const bulkDeleteConfirm = ref(false)
let mineController: AbortController | null = null
let writeController: AbortController | null = null

const selectedEntries = computed(() => myEntries.value.filter((entry) => selectedIds.value.has(entry.id)))
watch(bulkSelectMode, (enabled) => {
  if (!enabled) {
    selectedIds.value = new Set()
    bulkDeleteConfirm.value = false
  }
})
function toggleSelectEntry(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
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
    emit('changed')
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
    emit('changed')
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
  const rows: (string | number)[][] = source.map((entry) => [
    entry.kind === 'available' ? 'Verfügbar' : 'Blockiert',
    entry.share_with_management ? 'Freigegeben' : 'Privat',
    formatDateTimeDe(entry.starts_at, props.zone),
    formatDateTimeDe(entry.ends_at, props.zone),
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
  const rows: (string | number)[][] = []
  for (const group of groupedTeam.value) {
    for (const entry of group.entries) {
      rows.push([
        group.displayName,
        entry.kind === 'available' ? 'Verfügbar' : 'Blockiert',
        formatDateTimeDe(entry.starts_at, props.zone),
        formatDateTimeDe(entry.ends_at, props.zone),
        entry.time_zone,
      ])
    }
  }
  downloadCsv('luminovia-team-verfuegbarkeit.csv', ['Dozent', 'Status', 'Beginn', 'Ende', 'Zeitzone'], rows)
}

const initialWindow = defaultStartEnd(props.from, props.zone)
const form = reactive({
  id: '',
  version: 0,
  kind: 'available' as AvailabilityKind,
  starts_at: initialWindow.starts_at,
  ends_at: initialWindow.ends_at,
  time_zone: props.zone || 'UTC',
  notes: '',
  share_with_management: false,
})

const isEditing = computed(() => form.id.length > 0)
const formKindModel = computed<string>({
  get: () => form.kind,
  set: (value) => {
    form.kind = value === 'unavailable' ? 'unavailable' : 'available'
  },
})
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
const mineKindModel = computed<string>({
  get: () => mineKindFilter.value,
  set: (value) => {
    mineKindFilter.value = value === 'available' || value === 'unavailable' ? value : 'all'
  },
})
const mineVisibilityModel = computed<string>({
  get: () => mineVisibilityFilter.value,
  set: (value) => {
    mineVisibilityFilter.value = value === 'shared' || value === 'private' ? value : 'all'
  },
})
const mineActiveFilters = computed(() => {
  const pills: Array<{ key: 'search' | 'kind' | 'visibility'; label: string }> = []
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
function clearMineFilter(key: 'search' | 'kind' | 'visibility') {
  if (key === 'search') mineSearch.value = ''
  else if (key === 'kind') mineKindFilter.value = 'all'
  else mineVisibilityFilter.value = 'all'
}
function resetMineFilters() {
  mineSearch.value = ''
  mineKindFilter.value = 'all'
  mineVisibilityFilter.value = 'all'
}
const selectedUnshared = computed(() => selectedEntries.value.filter((entry) => !entry.share_with_management))
const selectedShared = computed(() => selectedEntries.value.filter((entry) => entry.share_with_management))
const selectedAvailable = computed(() => selectedEntries.value.filter((entry) => entry.kind === 'available'))
const selectedUnavailable = computed(() =>
  selectedEntries.value.filter((entry) => entry.kind === 'unavailable'),
)

function resetForm() {
  const window = defaultStartEnd(props.from, props.zone)
  form.id = ''
  form.version = 0
  form.kind = 'available'
  form.starts_at = window.starts_at
  form.ends_at = window.ends_at
  form.time_zone = props.zone || 'UTC'
  form.notes = ''
  form.share_with_management = false
}

function startEdit(entry: AvailabilityEntry) {
  myError.value = ''
  myNotice.value = ''
  confirmDeleteId.value = ''
  form.id = entry.id
  form.version = entry.version
  form.kind = entry.kind
  form.starts_at = isoToLocalInput(entry.starts_at, entry.time_zone)
  form.ends_at = isoToLocalInput(entry.ends_at, entry.time_zone)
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
      props.from.toISOString(),
      props.to.toISOString(),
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
  const startDt = localInputToIso(form.starts_at, form.time_zone)
  const endDt = localInputToIso(form.ends_at, form.time_zone)
  if (!startDt || !endDt) {
    myError.value = 'Bitte gib gültige Start- und Endzeiten sowie eine gültige Zeitzone an.'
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
    emit('changed')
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
    confirmDeleteId.value = ''
    myNotice.value = 'Verfügbarkeit gelöscht.'
    emit('changed')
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
const teamLoadState = ref<LoadState>('loading')
const teamRefreshing = ref(false)
const teamLoaded = ref(false)
const teamError = ref('')
const teamSearch = ref('')
const teamKindFilter = ref<TeamKindFilter>('all')
const teamKindModel = computed<string>({
  get: () => teamKindFilter.value,
  set: (value) => {
    teamKindFilter.value = value === 'available' || value === 'unavailable' ? value : 'all'
  },
})
const teamActiveFilters = computed(() => {
  const pills: Array<{ key: 'search' | 'kind'; label: string }> = []
  if (teamSearch.value.trim()) pills.push({ key: 'search', label: `Dozent: „${teamSearch.value.trim()}“` })
  if (teamKindFilter.value !== 'all') {
    pills.push({
      key: 'kind',
      label: `Status: ${teamKindFilter.value === 'available' ? 'Verfügbar' : 'Blockiert'}`,
    })
  }
  return pills
})
function clearTeamFilter(key: 'search' | 'kind') {
  if (key === 'search') teamSearch.value = ''
  else teamKindFilter.value = 'all'
}
function resetTeamFilters() {
  teamSearch.value = ''
  teamKindFilter.value = 'all'
}
let teamController: AbortController | null = null

const teamFromDate = ref(isoDateInZone(props.from, props.zone || 'UTC'))
const teamToDate = ref(isoDateInZone(props.to, props.zone || 'UTC'))
const teamStart = computed(() => {
  const safeZone = props.zone || 'UTC'
  const ms = startOfLocalDayEpochMs(teamFromDate.value, safeZone)
  return ms !== null ? new Date(ms) : props.from
})
const teamRawEnd = computed(() => {
  const safeZone = props.zone || 'UTC'
  const parsed = parseCivilDate(teamToDate.value)
  if (!parsed) return props.to
  const nextMs = startOfLocalDayEpochMs(addCalendarDays(teamToDate.value, 1), safeZone)
  if (nextMs !== null) return new Date(nextMs - 1)
  const fallbackMs = zonedWallClockToFirstEpochMs({ ...parsed, hour: 23, minute: 59, second: 59 }, safeZone)
  return fallbackMs !== null ? new Date(fallbackMs + 999) : props.to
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
  [() => props.from.getTime(), () => props.to.getTime(), () => session.value?.user.id ?? ''],
  ([fromMs, toMs, nextUser], oldValue) => {
    const prevUser = oldValue?.[2]
    const propChanged = !oldValue || fromMs !== oldValue[0] || toMs !== oldValue[1]
    if (propChanged) {
      teamFromDate.value = isoDateInZone(props.from, props.zone || 'UTC')
      teamToDate.value = isoDateInZone(props.to, props.zone || 'UTC')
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

onBeforeUnmount(() => {
  mineController?.abort()
  teamController?.abort()
  writeController?.abort()
})
</script>

<template>
  <Tabs v-model="activeTab" :items="tabItems" label="Verfügbarkeiten">
    <template #mine>
      <div class="grid gap-4 text-sm">
        <div class="grid gap-3 sm:grid-cols-2">
          <Card surface="tile" accent="mint" class="grid gap-1 p-4">
            <span class="text-xs font-medium text-muted-foreground">Verfügbar</span>
            <p class="text-xl font-semibold tabular-nums">{{ summary.availableCount }} Einträge</p>
            <p class="text-xs text-muted-foreground tabular-nums">
              {{ formatHours(summary.availableHours) }}
            </p>
          </Card>
          <Card surface="tile" accent="pink" class="grid gap-1 p-4">
            <span class="text-xs font-medium text-muted-foreground">Blockiert</span>
            <p class="text-xl font-semibold tabular-nums">{{ summary.unavailableCount }} Einträge</p>
            <p class="text-xs text-muted-foreground tabular-nums">
              {{ formatHours(summary.unavailableHours) }}
            </p>
          </Card>
        </div>

        <Alert v-if="myNotice" tone="success" role="status">{{ myNotice }}</Alert>
        <Alert v-if="myError" tone="destructive" role="alert">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span>{{ myError }}</span>
            <Button variant="outline" size="sm" @click="loadMine(true)">Neu laden</Button>
          </div>
        </Alert>

        <Card class="p-4">
          <form class="grid gap-3" @submit.prevent="submitEntry">
            <div class="flex items-center justify-between gap-2">
              <h3 class="font-semibold">
                {{ isEditing ? 'Verfügbarkeit bearbeiten' : 'Neue Verfügbarkeit eintragen' }}
              </h3>
              <Button v-if="isEditing" type="button" variant="ghost" size="sm" @click="cancelEdit">
                Abbrechen
              </Button>
            </div>

            <fieldset :disabled="myBusy" class="grid min-w-0 gap-3">
              <div class="grid gap-3 sm:grid-cols-2">
                <FieldLabel label="Art">
                  <Select v-model="formKindModel">
                    <option value="available">Verfügbar</option>
                    <option value="unavailable">Blockiert</option>
                  </Select>
                </FieldLabel>

                <FieldLabel label="Zeitzone">
                  <Select v-model="form.time_zone">
                    <option v-for="name in zones" :key="name" :value="name">{{ name }}</option>
                  </Select>
                </FieldLabel>
              </div>

              <div class="grid gap-3 sm:grid-cols-2">
                <FieldLabel label="Beginn">
                  <Input v-model="form.starts_at" type="datetime-local" required />
                </FieldLabel>

                <FieldLabel label="Ende">
                  <Input v-model="form.ends_at" type="datetime-local" required />
                </FieldLabel>
              </div>

              <FieldLabel
                label="Notiz (privat)"
                :hint="`${[...form.notes].length} / 2.000 Zeichen · Nur für dich sichtbar`"
              >
                <Textarea v-model="form.notes" maxlength="2000" rows="3" placeholder="Optionale Notiz" />
              </FieldLabel>

              <Checkbox v-model="form.share_with_management">
                Für Management &amp; Disposition freigeben
              </Checkbox>

              <div class="flex flex-wrap gap-2">
                <Button type="submit">
                  {{ isEditing ? 'Änderungen speichern' : 'Verfügbarkeit speichern' }}
                </Button>
                <Button v-if="isEditing" type="button" variant="outline" @click="cancelEdit">
                  Bearbeitung verwerfen
                </Button>
              </div>
            </fieldset>
          </form>
        </Card>

        <section class="grid gap-3" aria-label="Eigene Einträge">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2">
              <h3 class="font-semibold">Einträge im Zeitraum</h3>
              <Badge v-if="myRefreshing" variant="secondary" role="status">Wird aktualisiert …</Badge>
            </div>
            <div class="flex flex-wrap items-center gap-2">
              <Button
                v-if="sortedMyEntries.length"
                variant="outline"
                size="sm"
                shape="pill"
                :disabled="myBusy"
                @click="exportMyCsv(false)"
              >
                <Download class="size-4" aria-hidden="true" />
                CSV-Export
              </Button>
              <Button
                v-if="bulkSelectMode || myEntries.length"
                :variant="bulkSelectMode ? 'brand' : 'outline'"
                size="sm"
                :disabled="myBusy"
                :aria-pressed="bulkSelectMode"
                @click="bulkSelectMode = !bulkSelectMode"
              >
                Mehrfachauswahl
              </Button>
              <Button variant="ghost" size="sm" :disabled="myBusy" @click="loadMine(true)">
                Aktualisieren
              </Button>
            </div>
          </div>

          <div v-if="myEntries.length" class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto_auto] sm:items-end">
            <FieldLabel label="Eigene Einträge durchsuchen">
              <SearchField
                v-model="mineSearch"
                label="Notiz oder Zeitzone suchen"
                placeholder="Notiz oder Zeitzone…"
              />
            </FieldLabel>
            <FieldLabel label="Art">
              <Select v-model="mineKindModel">
                <option value="all">Alle Arten</option>
                <option value="available">Verfügbar</option>
                <option value="unavailable">Blockiert</option>
              </Select>
            </FieldLabel>
            <FieldLabel label="Sichtbarkeit">
              <Select v-model="mineVisibilityModel">
                <option value="all">Alle</option>
                <option value="shared">Freigegeben</option>
                <option value="private">Privat</option>
              </Select>
            </FieldLabel>
          </div>

          <div v-if="mineActiveFilters.length" class="flex flex-wrap items-center gap-2">
            <Button
              v-for="pill in mineActiveFilters"
              :key="pill.key"
              type="button"
              variant="outline"
              size="sm"
              shape="pill"
              class="h-7 gap-1 px-2.5 text-xs"
              @click="clearMineFilter(pill.key)"
            >
              {{ pill.label }}
              <X class="size-3" aria-hidden="true" />
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              shape="pill"
              class="h-7 px-2.5 text-xs"
              @click="resetMineFilters"
            >
              Filter zurücksetzen
            </Button>
          </div>

          <div
            v-if="bulkSelectMode && sortedMyEntries.length"
            role="region"
            aria-label="Mehrfachauswahl-Aktionen"
            class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-primary/30 bg-surface-muted/40 px-3 py-2"
          >
            <span class="text-xs font-semibold tabular-nums">{{ selectedIds.size }} ausgewählt</span>
            <div class="flex flex-wrap items-center gap-2">
              <Button variant="outline" size="sm" :disabled="myBusy" @click="selectAllEntries">
                Alle auswählen
              </Button>
              <Button
                variant="outline"
                size="sm"
                :disabled="myBusy || selectedUnshared.length === 0"
                @click="bulkUpdateSelectedEntries({ share_with_management: true }, 'freigegeben')"
              >
                Freigeben ({{ selectedUnshared.length }})
              </Button>
              <Button
                variant="outline"
                size="sm"
                :disabled="myBusy || selectedShared.length === 0"
                @click="bulkUpdateSelectedEntries({ share_with_management: false }, 'auf privat gesetzt')"
              >
                Privat setzen ({{ selectedShared.length }})
              </Button>
              <Button
                variant="outline"
                size="sm"
                :disabled="myBusy || selectedUnavailable.length === 0"
                @click="bulkUpdateSelectedEntries({ kind: 'available' }, 'auf verfügbar gesetzt')"
              >
                Verfügbar ({{ selectedUnavailable.length }})
              </Button>
              <Button
                variant="outline"
                size="sm"
                :disabled="myBusy || selectedAvailable.length === 0"
                @click="bulkUpdateSelectedEntries({ kind: 'unavailable' }, 'auf blockiert gesetzt')"
              >
                Blockiert ({{ selectedAvailable.length }})
              </Button>
              <Button
                variant="outline"
                size="sm"
                :disabled="myBusy || selectedIds.size === 0"
                @click="exportMyCsv(true)"
              >
                <Download class="size-4" aria-hidden="true" />
                Auswahl CSV ({{ selectedIds.size }})
              </Button>
              <template v-if="bulkDeleteConfirm && selectedIds.size > 0">
                <Button variant="destructive" size="sm" :disabled="myBusy" @click="deleteSelectedEntries">
                  {{ selectedIds.size }} wirklich löschen
                </Button>
                <Button variant="ghost" size="sm" :disabled="myBusy" @click="bulkDeleteConfirm = false">
                  Abbrechen
                </Button>
              </template>
              <Button
                v-else
                variant="outline"
                size="sm"
                class="text-danger hover:border-danger/60 hover:bg-danger/10"
                :disabled="myBusy || selectedIds.size === 0"
                @click="bulkDeleteConfirm = true"
              >
                <Trash2 class="size-4" aria-hidden="true" />
                Löschen ({{ selectedIds.size }})
              </Button>
              <Button
                variant="ghost"
                size="sm"
                :disabled="myBusy || selectedIds.size === 0"
                @click="clearSelectedEntries"
              >
                Auswahl leeren
              </Button>
            </div>
          </div>

          <AsyncState v-if="myLoadState !== 'ready'" :state="myLoadState" @retry="loadMine(true)" />

          <AsyncState
            v-else-if="!sortedMyEntries.length"
            state="empty"
            message="Keine passenden eigenen Einträge gefunden."
          />

          <div v-else class="grid gap-3">
            <Card v-for="entry in sortedMyEntries" :key="entry.id" class="list-row-virtual grid gap-2 p-4">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-2">
                  <Checkbox
                    v-if="bulkSelectMode"
                    :model-value="selectedIds.has(entry.id)"
                    :disabled="myBusy"
                    aria-label="Verfügbarkeit auswählen"
                    class="min-h-6 gap-0"
                    @update:model-value="toggleSelectEntry(entry.id)"
                  />
                  <Badge :variant="entry.kind === 'available' ? 'success' : 'danger'">
                    {{ entry.kind === 'available' ? 'Verfügbar' : 'Blockiert' }}
                  </Badge>
                  <Badge :variant="entry.share_with_management ? 'info' : 'neutral'">
                    {{ entry.share_with_management ? 'Freigegeben' : 'Privat' }}
                  </Badge>
                </div>
                <span class="text-xs text-muted-foreground">{{ entry.time_zone }}</span>
              </div>

              <p class="font-medium tabular-nums">
                {{ formatDateTimeDe(entry.starts_at, props.zone) }} –
                {{ formatDateTimeDe(entry.ends_at, props.zone) }}
              </p>

              <p v-if="entry.notes" class="whitespace-pre-wrap text-xs text-muted-foreground wrap-anywhere">
                {{ entry.notes }}
              </p>

              <div class="flex flex-wrap items-center gap-2 pt-1">
                <Button variant="outline" size="sm" :disabled="myBusy" @click="startEdit(entry)">
                  Bearbeiten
                </Button>

                <template v-if="confirmDeleteId === entry.id">
                  <Button variant="destructive" size="sm" :disabled="myBusy" @click="deleteEntry(entry)">
                    Wirklich löschen
                  </Button>
                  <Button variant="ghost" size="sm" :disabled="myBusy" @click="confirmDeleteId = ''">
                    Abbrechen
                  </Button>
                </template>
                <Button
                  v-else
                  variant="ghost"
                  size="sm"
                  :disabled="myBusy"
                  @click="confirmDeleteId = entry.id"
                >
                  Löschen
                </Button>
              </div>
            </Card>
          </div>
        </section>
      </div>
    </template>

    <template v-if="canViewTeam" #team>
      <div class="grid gap-4 text-sm">
        <div v-if="teamEntries.length" class="flex flex-wrap items-center gap-2">
          <Badge variant="secondary">Dozenten: {{ teamSummary.lecturers }}</Badge>
          <Badge variant="success">Verfügbar: {{ teamSummary.available }}</Badge>
          <Badge variant="danger">Blockiert: {{ teamSummary.unavailable }}</Badge>
          <Badge v-if="teamRefreshing" variant="secondary" role="status">Wird aktualisiert …</Badge>
        </div>

        <Alert v-if="teamWindowClamped" tone="info" role="status">
          Die Team-Übersicht ist auf maximal 90 Tage ab dem Startdatum begrenzt (bis
          {{ formatDateTimeDe(teamWindowTo, props.zone) }}).
        </Alert>

        <Alert v-if="teamError" tone="destructive" role="alert">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span>{{ teamError }}</span>
            <Button variant="outline" size="sm" @click="loadTeam(true)">Neu laden</Button>
          </div>
        </Alert>

        <div class="grid gap-3 sm:grid-cols-[1fr_1fr_auto] sm:items-end">
          <FieldLabel label="Team Von">
            <Input v-model="teamFromDate" type="date" :aria-invalid="teamRangeInvalid" />
          </FieldLabel>
          <FieldLabel label="Team Bis">
            <Input v-model="teamToDate" type="date" :aria-invalid="teamRangeInvalid" />
          </FieldLabel>
          <Button variant="outline" size="sm" :disabled="teamRangeInvalid" @click="loadTeam(true)">
            Zeitraum laden
          </Button>
        </div>

        <div class="grid gap-3 sm:grid-cols-2">
          <FieldLabel label="Dozent filtern">
            <SearchField v-model="teamSearch" label="Nach Dozent suchen" placeholder="Name eingeben…" />
          </FieldLabel>

          <FieldLabel label="Status">
            <Select v-model="teamKindModel">
              <option value="all">Alle Status</option>
              <option value="available">Nur Verfügbar</option>
              <option value="unavailable">Nur Blockiert</option>
            </Select>
          </FieldLabel>
        </div>

        <div v-if="teamActiveFilters.length" class="flex flex-wrap items-center gap-2">
          <Button
            v-for="pill in teamActiveFilters"
            :key="pill.key"
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            class="h-7 gap-1 px-2.5 text-xs"
            @click="clearTeamFilter(pill.key)"
          >
            {{ pill.label }}
            <X class="size-3" aria-hidden="true" />
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            shape="pill"
            class="h-7 px-2.5 text-xs"
            @click="resetTeamFilters"
          >
            Filter zurücksetzen
          </Button>
        </div>

        <div class="flex flex-wrap justify-end gap-2">
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="!groupedTeam.length"
            @click="exportTeamCsv"
          >
            <Download class="size-4" aria-hidden="true" />
            CSV-Export
          </Button>
        </div>

        <AsyncState v-if="teamLoadState !== 'ready'" :state="teamLoadState" @retry="loadTeam(true)" />

        <AsyncState
          v-else-if="!groupedTeam.length"
          state="empty"
          message="Keine passenden freigegebenen Einträge gefunden."
        />

        <div v-else class="grid gap-3">
          <Card v-for="group in groupedTeam" :key="group.userId" class="grid gap-3 p-4">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <h3 class="font-semibold">{{ group.displayName }}</h3>
              <Badge variant="secondary">{{ group.entries.length }} Einträge</Badge>
            </div>

            <div class="grid gap-2">
              <div
                v-for="entry in group.entries"
                :key="entry.id"
                class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline pt-2"
              >
                <div class="flex flex-wrap items-center gap-2">
                  <Badge :variant="entry.kind === 'available' ? 'success' : 'danger'">
                    {{ entry.kind === 'available' ? 'Verfügbar' : 'Blockiert' }}
                  </Badge>
                  <span class="tabular-nums">
                    {{ formatDateTimeDe(entry.starts_at, props.zone) }} –
                    {{ formatDateTimeDe(entry.ends_at, props.zone) }}
                  </span>
                </div>
                <span class="text-xs text-muted-foreground">{{ entry.time_zone }}</span>
              </div>
            </div>
          </Card>
        </div>
      </div>
    </template>
  </Tabs>
</template>
