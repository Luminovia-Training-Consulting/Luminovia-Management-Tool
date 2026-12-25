<script setup lang="ts">
import { computed, onMounted, onScopeDispose, onUnmounted, ref, shallowRef } from 'vue'
import { addCalendarDays } from '../../../shared/courses/instants'
import { abortSignalAny } from '~/lib/abort-signal'
import { adminFailure, type AdminContext } from '~/lib/admin'
import {
  auditPage,
  auditExport,
  clearAuditActivity,
  formatAuditAction,
  formatResourceKind,
  initialFilter,
  auditRange,
  type AuditBadgeVariant,
  type AuditPage,
} from '~/lib/admin-audit'
import { downloadCsv } from '~/lib/csv-export'
import { deCollator, getDateTimeFormatter } from '~/lib/format-cache'
import type { DocumentCursor } from '~/lib/profile'
import { saveBlob } from '~/lib/document-download'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const PAGE_SIZE = 40
const props = defineProps<{ ctx: AdminContext }>()
const defaults = initialFilter(props.ctx.zone)
const draft = ref({ ...defaults })
const applied = shallowRef({ ...defaults })
const actorFilter = ref('')
const resourceKindFilter = ref('')
const fullRangeItems = shallowRef<AuditPage['items']>()
const fullRangeCapped = ref(false)
const fullRangeBusy = ref(false)
const rangePage = ref(0)
const copiedResourceId = ref('')
const stack = shallowRef<DocumentCursor[]>([])
const data = shallowRef<AuditPage>()
const knownActions = shallowRef<string[]>([])
const canClear = ref(false)
const error = ref<'unavailable' | 'denied'>()
const warning = ref('')
const notice = ref('')
const busy = ref(false)
const clearOpen = ref(false)
const clearConfirmed = ref(false)
const clearing = ref(false)
const clearError = ref('')
let activeController: AbortController | undefined
let activeKind: 'silent' | 'user' | 'export' | undefined
let rangeController: AbortController | undefined
let copyResourceTimer: ReturnType<typeof setTimeout> | undefined

const DATE_PRESETS = [
  { label: 'Heute', days: 1, title: 'Nur heute' },
  { label: '7 Tage', days: 7, title: 'Letzte 7 Kalendertage inkl. heute' },
  { label: '30 Tage', days: 30, title: 'Letzte 30 Kalendertage inkl. heute' },
  { label: '90 Tage', days: 90, title: 'Letzte 90 Kalendertage inkl. heute' },
] as const

const CHANGED_FIELD_LABELS: Record<string, string> = {
  title: 'Titel',
  name: 'Name',
  short_name: 'Kurzname',
  theme_color: 'Designfarbe',
  email: 'E-Mail',
  phone: 'Telefon',
  status: 'Status',
  role: 'Rolle',
  roles: 'Rollen',
  active: 'Aktiv',
  archived_at: 'Gesperrt am',
  notes: 'Notizen',
  description: 'Beschreibung',
  display_name: 'Anzeigename',
  time_zone: 'Zeitzone',
  locale: 'Sprache',
  street: 'Straße',
  city: 'Stadt',
  country: 'Land',
  postal_code: 'Postleitzahl',
  industry: 'Branche',
  tags: 'Tags',
  priority: 'Priorität',
  assigned_to: 'Zugewiesen an',
  expires_at: 'Gültig bis',
  effective_from: 'Gültig ab',
  acknowledged_at: 'Bestätigt am',
  password: 'Passwort',
  credentials: 'Zugangsdaten',
  port: 'Port',
  host: 'Server',
  security: 'Verschlüsselung',
  sender_name: 'Absendername',
  sender_email: 'Absenderadresse',
  lms_enabled: 'LMS aktiviert',
}

function formatChangedField(field: string): string {
  return CHANGED_FIELD_LABELS[field] ?? field.replaceAll('_', ' ')
}

function todayInZone(): string {
  const parts = getDateTimeFormatter('en-US', {
    timeZone: props.ctx.zone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(Date.now())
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

function presetRange(days: number): { from: string; to: string } {
  const today = todayInZone()
  return {
    from: days <= 1 ? today : addCalendarDays(today, -(days - 1)),
    to: today,
  }
}

function isPresetActive(days: number): boolean {
  const range = presetRange(days)
  return draft.value.from === range.from && draft.value.to === range.to
}

function applyPreset(days: number) {
  const range = presetRange(days)
  draft.value.from = range.from
  draft.value.to = range.to
  void load([], true)
}

async function copyResourceId(id: string) {
  try {
    await navigator.clipboard.writeText(id)
    copiedResourceId.value = id
    clearTimeout(copyResourceTimer)
    copyResourceTimer = setTimeout(() => {
      if (copiedResourceId.value === id) copiedResourceId.value = ''
    }, 2000)
  } catch {
    copiedResourceId.value = ''
  }
}

function abortActive() {
  activeController?.abort()
  activeController = undefined
  activeKind = undefined
}
function abortRange() {
  rangeController?.abort()
  rangeController = undefined
  fullRangeBusy.value = false
}
onScopeDispose(() => {
  abortActive()
  abortRange()
  clearTimeout(copyResourceTimer)
})

const auditTimeFormatter = computed(() =>
  getDateTimeFormatter('de-DE', {
    dateStyle: 'medium',
    timeStyle: 'medium',
    timeZone: applied.value.zone,
  }),
)

function formatTimestamp(iso: string): string {
  const ms = Date.parse(iso)
  return Number.isNaN(ms) ? iso : auditTimeFormatter.value.format(new Date(ms))
}

const hasLocalFilter = computed(() => Boolean(actorFilter.value || resourceKindFilter.value))
const usingFullRange = computed(() => Boolean(fullRangeItems.value && hasLocalFilter.value))
const filterSourceItems = computed(() => fullRangeItems.value ?? data.value?.items ?? [])

const actorOptions = computed(() => {
  const names = new Set<string>()
  for (const item of filterSourceItems.value) {
    if (item.actor_name) names.add(item.actor_name)
  }
  if (actorFilter.value) names.add(actorFilter.value)
  return [...names].sort((a, b) => deCollator.compare(a, b))
})

const resourceKindOptions = computed(() => {
  const kinds = new Set<string>()
  for (const item of filterSourceItems.value) {
    if (item.resource_kind) kinds.add(item.resource_kind)
  }
  if (resourceKindFilter.value) kinds.add(resourceKindFilter.value)
  return [...kinds]
    .map((value) => ({ value, label: formatResourceKind(value) }))
    .sort((a, b) => deCollator.compare(a.label, b.label))
})

const filteredRangeItems = computed(() =>
  filterSourceItems.value.filter((item) => {
    if (actorFilter.value && (item.actor_name || '') !== actorFilter.value) return false
    if (resourceKindFilter.value && (item.resource_kind || '') !== resourceKindFilter.value) return false
    return true
  }),
)

const visibleItems = computed(() => {
  if (!usingFullRange.value) return filteredRangeItems.value
  const start = rangePage.value * PAGE_SIZE
  return filteredRangeItems.value.slice(start, start + PAGE_SIZE)
})
const rangeHasNext = computed(
  () => usingFullRange.value && (rangePage.value + 1) * PAGE_SIZE < filteredRangeItems.value.length,
)

const activeFilterCount = computed(() => {
  let count = 0
  if (draft.value.from !== defaults.from) count++
  if (draft.value.to !== defaults.to) count++
  if (draft.value.action !== '') count++
  if (draft.value.search.trim() !== '') count++
  if (actorFilter.value !== '') count++
  if (resourceKindFilter.value !== '') count++
  return count
})

const actionOptions = computed(() =>
  knownActions.value
    .map((name) => ({ value: name, ...formatAuditAction(name) }))
    .sort((a, b) => deCollator.compare(a.label, b.label)),
)

const actionSelectItems = computed<PortalSelectItem[]>(() => [
  selectItem('Alle Aktionen', ''),
  ...actionOptions.value.map((option) => selectItem(option.label, option.value)),
])

const actorSelectItems = computed<PortalSelectItem[]>(() => [
  selectItem('Alle Akteure', ''),
  ...actorOptions.value.map((actor) => selectItem(actor, actor)),
])

const resourceKindSelectItems = computed<PortalSelectItem[]>(() => [
  selectItem('Alle Typen', ''),
  ...resourceKindOptions.value.map((kind) => selectItem(kind.label, kind.value)),
])

type NuxtBadgeColor = 'primary' | 'secondary' | 'neutral' | 'success' | 'warning' | 'info' | 'error'
type NuxtBadgeVariant = 'solid' | 'outline' | 'soft' | 'subtle'

function badgeProps(variant: AuditBadgeVariant): { color: NuxtBadgeColor; variant: NuxtBadgeVariant } {
  switch (variant) {
    case 'default':
      return { color: 'primary', variant: 'subtle' }
    case 'secondary':
      return { color: 'neutral', variant: 'soft' }
    case 'outline':
    case 'neutral':
      return { color: 'neutral', variant: 'outline' }
    case 'success':
      return { color: 'success', variant: 'subtle' }
    case 'warning':
      return { color: 'warning', variant: 'subtle' }
    case 'info':
      return { color: 'info', variant: 'subtle' }
    case 'danger':
      return { color: 'error', variant: 'subtle' }
  }
}

function mergeActions(incoming: string[]) {
  if (!incoming.length) return
  const merged = new Set([...knownActions.value, ...incoming])
  knownActions.value = [...merged].sort((a, b) => deCollator.compare(a, b))
}

async function ensureFullRangeForFilter() {
  if (!hasLocalFilter.value || !data.value) return
  if (!data.value.has_more && !stack.value.length) return
  if (fullRangeItems.value || fullRangeCapped.value || fullRangeBusy.value || clearing.value) return
  abortRange()
  const ctrl = new AbortController()
  rangeController = ctrl
  const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
  fullRangeBusy.value = true
  try {
    const result = await auditExport({ ...props.ctx, signal }, auditRange(applied.value))
    if (signal.aborted) return
    fullRangeItems.value = result.items
    fullRangeCapped.value = false
    rangePage.value = 0
  } catch (cause) {
    if (signal.aborted) return
    if (adminFailure(cause) === 'denied') {
      data.value = undefined
      fullRangeItems.value = undefined
      knownActions.value = []
      canClear.value = false
      error.value = 'denied'
    } else if ((cause as { code?: string })?.code === '54000') {
      fullRangeCapped.value = true
    } else {
      warning.value =
        'Gesamter Zeitraum konnte für den Filter nicht geladen werden. Es wird nur die aktuelle Seite gefiltert.'
    }
  } finally {
    if (rangeController === ctrl) {
      rangeController = undefined
      fullRangeBusy.value = false
    }
  }
}

function onLocalFilterChange(kind: 'actor' | 'resource', raw: unknown) {
  const next = fromSelectValue(raw)
  if (kind === 'actor') actorFilter.value = next
  else resourceKindFilter.value = next
  rangePage.value = 0
  if (hasLocalFilter.value) {
    void ensureFullRangeForFilter()
  }
}

function resetFilters() {
  abortRange()
  draft.value = { ...defaults }
  actorFilter.value = ''
  resourceKindFilter.value = ''
  fullRangeItems.value = undefined
  fullRangeCapped.value = false
  rangePage.value = 0
  void load([], true)
}

async function load(cursors: DocumentCursor[] = stack.value, change = false, silent = false) {
  if (clearing.value) return
  if (silent && activeController) return
  const filter = change ? { ...draft.value } : applied.value
  warning.value = ''
  if (!silent) notice.value = ''
  try {
    auditRange(filter)
  } catch {
    warning.value = 'Bitte wähle einen gültigen Zeitraum bis 93 Tage.'
    return
  }
  abortActive()
  if (change) {
    abortRange()
    fullRangeItems.value = undefined
    fullRangeCapped.value = false
    rangePage.value = 0
  }
  const ctrl = new AbortController()
  activeController = ctrl
  activeKind = silent ? 'silent' : 'user'
  const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
  busy.value = true
  if (!silent) {
    error.value = undefined
  }
  try {
    const result = await auditPage({ ...props.ctx, signal }, auditRange(filter), cursors.at(-1))
    if (signal.aborted) return
    data.value = result
    mergeActions(result.actions)
    canClear.value = result.can_clear
    applied.value = filter
    stack.value = cursors
    if (hasLocalFilter.value && (result.has_more || cursors.length) && (change || !fullRangeItems.value)) {
      void ensureFullRangeForFilter()
    }
  } catch (cause) {
    if (signal.aborted) return
    const kind = adminFailure(cause)
    if (kind === 'denied') {
      data.value = undefined
      fullRangeItems.value = undefined
      knownActions.value = []
      canClear.value = false
      error.value = 'denied'
    } else if (!silent || !data.value) {
      error.value = kind
    }
  } finally {
    if (activeController === ctrl) {
      activeController = undefined
      activeKind = undefined
      busy.value = false
    }
  }
}
function refresh() {
  if (
    !clearing.value &&
    activeKind !== 'user' &&
    activeKind !== 'export' &&
    document.visibilityState === 'visible'
  ) {
    void load(stack.value, false, true)
  }
}
function openClearDialog() {
  clearConfirmed.value = false
  clearError.value = ''
  clearOpen.value = true
}
async function confirmClear() {
  if (clearing.value || !canClear.value || !clearConfirmed.value) return
  abortActive()
  abortRange()
  clearing.value = true
  clearError.value = ''
  notice.value = ''
  warning.value = ''
  let shouldReload = false
  try {
    const result = await clearAuditActivity(props.ctx)
    if (props.ctx.signal.aborted) return
    clearOpen.value = false
    clearConfirmed.value = false
    notice.value =
      result.removed === 1
        ? '1 Eintrag im Verwaltungsprotokoll wurde bereinigt.'
        : `${result.removed} Einträge im Verwaltungsprotokoll wurden bereinigt.`
    stack.value = []
    fullRangeItems.value = undefined
    fullRangeCapped.value = false
    rangePage.value = 0
    shouldReload = true
  } catch (cause) {
    if (props.ctx.signal.aborted) return
    if (adminFailure(cause) === 'denied') {
      clearOpen.value = false
      data.value = undefined
      fullRangeItems.value = undefined
      knownActions.value = []
      canClear.value = false
      error.value = 'denied'
    } else {
      clearError.value = 'Protokoll konnte nicht bereinigt werden. Bitte versuche es erneut.'
    }
  } finally {
    clearing.value = false
  }
  if (shouldReload && !props.ctx.signal.aborted) {
    await load([], false, true)
  }
}
onMounted(() => {
  void load()
  window.addEventListener('focus', refresh)
})
onUnmounted(() => window.removeEventListener('focus', refresh))
async function download(format: 'json' | 'csv') {
  if (clearing.value || !data.value || activeKind === 'export') return
  abortActive()
  const ctrl = new AbortController()
  activeController = ctrl
  activeKind = 'export'
  const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
  busy.value = true
  warning.value = ''
  try {
    const result = await auditExport({ ...props.ctx, signal }, auditRange(applied.value))
    if (signal.aborted) return
    const filteredItems = result.items.filter((item) => {
      if (actorFilter.value && (item.actor_name || '') !== actorFilter.value) return false
      if (resourceKindFilter.value && (item.resource_kind || '') !== resourceKindFilter.value) return false
      return true
    })
    if (format === 'json') {
      saveBlob(
        new Blob([JSON.stringify({ ...result, items: filteredItems }, null, 2)], {
          type: 'application/json',
        }),
        `Aktivitaeten-${applied.value.from}-bis-${applied.value.to}.json`,
      )
    } else {
      downloadCsv(
        `Aktivitaeten-${applied.value.from}-bis-${applied.value.to}.csv`,
        [
          'Zeitpunkt',
          'Akteur',
          'Aktion',
          'Kategorie',
          'Technischer Schlüssel',
          'Ressourcentyp',
          'Ressourcen-ID',
          'Geänderte Felder',
          'Betrag',
          'Währung',
        ],
        filteredItems.map((item) => {
          const meta = formatAuditAction(item.action)
          return [
            formatTimestamp(item.created_at),
            item.actor_name || '',
            meta.label,
            meta.category,
            item.action,
            formatResourceKind(item.resource_kind),
            item.resource_id ?? '',
            item.changed_fields
              ?.filter((f): f is string => Boolean(f))
              .map(formatChangedField)
              .join(', ') ?? '',
            item.payment?.amount ?? '',
            item.payment?.currency ?? '',
          ]
        }),
      )
    }
  } catch (cause) {
    if (signal.aborted) return
    if (adminFailure(cause) === 'denied') {
      data.value = undefined
      fullRangeItems.value = undefined
      knownActions.value = []
      canClear.value = false
      error.value = 'denied'
    } else
      warning.value =
        (cause as { code?: string })?.code === '54000'
          ? 'Mehr als 1.000 Einträge. Bitte schränke den Filter ein.'
          : 'Export konnte nicht geladen werden.'
  } finally {
    if (activeController === ctrl) {
      activeController = undefined
      activeKind = undefined
      busy.value = false
    }
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      title="Aktivitätsprotokoll"
      description="Ereignisse nach Zeitraum, Aktion oder Suchbegriff filtern und exportieren."
    >
      <template v-if="canClear" #actions>
        <UButton
          color="neutral"
          variant="outline"
          icon="i-lucide-trash-2"
          class="rounded-full border-danger/35 text-danger hover:bg-danger/10"
          :disabled="busy || clearing"
          @click="openClearDialog"
        >
          Protokoll bereinigen
        </UButton>
      </template>
    </PageHeader>
    <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'p-4' }">
      <form class="grid min-w-0 gap-3 sm:grid-cols-2 xl:grid-cols-4" @submit.prevent="load([], true)">
        <div class="flex flex-wrap items-center gap-1.5 sm:col-span-2 xl:col-span-4">
          <span class="me-1 text-xs font-medium text-muted">Zeitraum:</span>
          <UButton
            v-for="preset in DATE_PRESETS"
            :key="preset.days"
            type="button"
            size="sm"
            :color="isPresetActive(preset.days) ? 'primary' : 'neutral'"
            :variant="isPresetActive(preset.days) ? 'soft' : 'outline'"
            :title="preset.title"
            class="rounded-full"
            :disabled="busy || clearing"
            @click="applyPreset(preset.days)"
          >
            {{ preset.label }}
          </UButton>
        </div>
        <label class="grid gap-1 text-sm font-medium"
          >Von<UInput
            :model-value="draft.from"
            type="date"
            required
            @update:model-value="draft.from = String($event ?? '')"
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Bis<UInput
            :model-value="draft.to"
            type="date"
            required
            @update:model-value="draft.to = String($event ?? '')"
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Aktion<USelect
            :model-value="toSelectValue(draft.action)"
            :items="actionSelectItems"
            value-key="value"
            label-key="label"
            @update:model-value="draft.action = fromSelectValue($event)"
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Suche<SearchField
            v-model="draft.search"
            label="Protokoll durchsuchen"
            maxlength="160"
            placeholder="Person oder Vorgang"
        /></label>
        <label v-if="actorOptions.length" class="grid gap-1 text-sm font-medium"
          >{{ fullRangeCapped ? 'Akteur (nur Seite)' : 'Akteur'
          }}<USelect
            :model-value="toSelectValue(actorFilter)"
            :items="actorSelectItems"
            value-key="value"
            label-key="label"
            :disabled="fullRangeBusy"
            @update:model-value="onLocalFilterChange('actor', $event)"
        /></label>
        <label v-if="resourceKindOptions.length" class="grid gap-1 text-sm font-medium"
          >{{ fullRangeCapped ? 'Ressourcentyp (nur Seite)' : 'Ressourcentyp'
          }}<USelect
            :model-value="toSelectValue(resourceKindFilter)"
            :items="resourceKindSelectItems"
            value-key="value"
            label-key="label"
            :disabled="fullRangeBusy"
            @update:model-value="onLocalFilterChange('resource', $event)"
        /></label>
        <div class="flex flex-wrap items-center gap-2 sm:col-span-2 xl:col-span-4">
          <UButton type="submit" color="primary" class="rounded-full" :disabled="busy || clearing">
            Filter anwenden
          </UButton>
          <UButton
            v-if="activeFilterCount > 0"
            type="button"
            color="neutral"
            variant="ghost"
            icon="i-lucide-rotate-ccw"
            class="rounded-full"
            :disabled="busy || clearing"
            @click="resetFilters"
          >
            Filter zurücksetzen
          </UButton>
          <UBadge v-if="activeFilterCount > 0" color="info" variant="subtle" class="tabular-nums">
            {{ activeFilterCount }} Filter aktiv
          </UBadge>
          <ExportButton
            format="json"
            :disabled="
              busy ||
              clearing ||
              fullRangeBusy ||
              (!visibleItems.length && (usingFullRange || !data?.has_more || fullRangeCapped))
            "
            @click="download('json')"
            >Gefiltertes JSON laden</ExportButton
          >
          <ExportButton
            format="csv"
            :disabled="
              busy ||
              clearing ||
              fullRangeBusy ||
              (!visibleItems.length && (usingFullRange || !data?.has_more || fullRangeCapped))
            "
            @click="download('csv')"
            >CSV exportieren</ExportButton
          >
        </div>
      </form>
    </UCard>
    <p class="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-muted tabular-nums wrap-anywhere">
      <span>
        {{ applied.from }} – {{ applied.to }} · {{ applied.zone }} ·
        {{ applied.action ? formatAuditAction(applied.action).label : 'Alle Aktionen' }}
        {{ applied.search ? `· „${applied.search}“` : '' }}
        <template v-if="usingFullRange">
          · {{ filteredRangeItems.length }} Treffer im Zeitraum · Seite {{ rangePage + 1 }}
        </template>
        <template v-else> · Seite {{ stack.length + 1 }}</template>
      </span>
      <span v-if="(busy || fullRangeBusy) && data" class="text-xs">Wird aktualisiert…</span>
    </p>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="warning" color="error" variant="subtle" role="alert" :description="warning" />
    <UAlert
      v-if="fullRangeCapped && hasLocalFilter"
      color="warning"
      variant="subtle"
      role="status"
      description="Mehr als 1.000 Einträge im Zeitraum – Akteur- und Ressourcentyp-Filter gelten daher nur für die aktuelle Seite (max. 40 Einträge). Bitte Zeitraum einschränken."
    />
    <AsyncState v-if="error && !data" :state="error" @retry="load(stack)" />
    <AsyncState v-else-if="!data" state="loading" />
    <template v-else>
      <UAlert
        v-if="error"
        color="error"
        variant="subtle"
        role="alert"
        description="Aktualisierung fehlgeschlagen. Es wird der zuletzt geladene Stand angezeigt."
      />
      <AsyncState
        v-if="!visibleItems.length"
        state="empty"
        message="Keine sichtbaren Einträge für diesen Filter."
      />
      <UCard v-else :class="[portalCardClass({ accent: 'lilac' }), 'overflow-hidden']" :ui="{ body: 'p-0' }">
        <ol class="divide-y divide-hairline/80" :aria-busy="busy || fullRangeBusy">
          <li
            v-for="item in visibleItems"
            :key="item.id"
            class="list-row-virtual grid gap-1.5 p-4 text-sm wrap-anywhere"
          >
            <div class="flex flex-wrap items-center gap-2">
              <strong>{{ formatAuditAction(item.action).label }}</strong>
              <UBadge
                :color="badgeProps(formatAuditAction(item.action).variant).color"
                :variant="badgeProps(formatAuditAction(item.action).variant).variant"
              >
                {{ formatAuditAction(item.action).category }}
              </UBadge>
              <code
                class="rounded bg-surface-muted px-1.5 py-0.5 font-mono text-xs text-muted"
                :title="item.action"
                >{{ item.action }}</code
              >
            </div>
            <span class="tabular-nums"
              >{{ item.actor_name || '–' }} · {{ formatTimestamp(item.created_at) }}</span
            >
            <span v-if="item.resource_id" class="flex flex-wrap items-center gap-1.5 text-muted">
              <span v-if="item.resource_kind">{{ formatResourceKind(item.resource_kind) }}</span>
              <code class="font-mono text-xs tabular-nums">{{ item.resource_id }}</code>
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                :icon="copiedResourceId === item.resource_id ? 'i-lucide-check' : 'i-lucide-copy'"
                class="h-6 min-h-6 rounded-full px-2 text-xs"
                :aria-label="`Ressourcen-ID kopieren: ${item.resource_id}`"
                @click="copyResourceId(item.resource_id)"
              >
                {{ copiedResourceId === item.resource_id ? 'Kopiert' : 'Kopieren' }}
              </UButton>
            </span>
            <span v-if="item.changed_fields?.length" class="text-xs text-muted">
              Geänderte Felder:
              {{
                item.changed_fields
                  .filter((f): f is string => Boolean(f))
                  .map(formatChangedField)
                  .join(', ')
              }}
            </span>
            <span v-if="item.payment" class="font-medium tabular-nums"
              >{{ item.payment.amount }} {{ item.payment.currency }}</span
            >
          </li>
        </ol>
      </UCard>
    </template>
    <div v-if="data" class="flex flex-wrap gap-2">
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="
          usingFullRange
            ? rangePage === 0 || busy || clearing || fullRangeBusy
            : !stack.length || busy || clearing
        "
        @click="usingFullRange ? (rangePage = Math.max(0, rangePage - 1)) : load(stack.slice(0, -1))"
        >Zurück</UButton
      >
      <UButton
        color="primary"
        variant="soft"
        class="rounded-full"
        :disabled="busy || clearing || fullRangeBusy"
        @click="load(stack, false, false)"
        >Aktualisieren</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="
          usingFullRange
            ? !rangeHasNext || busy || clearing || fullRangeBusy
            : busy || clearing || !data.next_cursor
        "
        @click="usingFullRange ? rangePage++ : data.next_cursor && load([...stack, data.next_cursor])"
        >Weiter</UButton
      >
    </div>
    <UModal
      :open="clearOpen"
      :dismissible="!clearing"
      :close="!clearing"
      title="Protokoll bereinigen?"
      description="Entfernt die angezeigten Einträge aus der Verwaltungsaktivitätsansicht."
      @update:open="!clearing && (clearOpen = $event)"
    >
      <template #body>
        <div class="grid gap-3">
          <UAlert
            color="warning"
            variant="subtle"
            role="status"
            description="Diese Aktion leert die Einträge des Verwaltungsprotokolls. Das zugrunde liegende Audit-Protokoll bleibt vollständig erhalten."
          />
          <UAlert v-if="clearError" color="error" variant="subtle" role="alert" :description="clearError" />
          <UCheckbox
            :model-value="clearConfirmed"
            :disabled="clearing"
            label="Ich bestätige, dass die Einträge im Verwaltungsprotokoll bereinigt werden sollen."
            @update:model-value="clearConfirmed = $event === true"
          />
        </div>
      </template>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="clearing"
            @click="clearOpen = false"
          >
            Abbrechen
          </UButton>
          <UButton
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="clearing || !clearConfirmed"
            @click="confirmClear"
          >
            {{ clearing ? 'Bereinigt…' : 'Jetzt bereinigen' }}
          </UButton>
        </div>
      </template>
    </UModal>
  </section>
</template>
