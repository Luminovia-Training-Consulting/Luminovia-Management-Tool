<script setup lang="ts">
import { Download, Trash2, X } from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import Dialog from '~/components/ui/Dialog.vue'
const AgendaInvites = defineAsyncComponent(() => import('./AgendaInvites.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
import type { GlobalEvent } from '../../../shared/calendar/publications-schema'
import {
  managedEvents,
  changeEvent,
  eventForm,
  eventPayload,
  type Cursor,
  type EventAction,
  type EventForm,
} from '~/lib/agenda-tools'
import { courseTime } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
const props = defineProps<{ day: string; from: Date; to: Date; zone: string }>()
const emit = defineEmits<{ changed: [] }>()
const portal = usePortal()
const { session, permissions } = usePortalAuth()
const { roles } = useSessionRoles(() => permissions.value.includes('courses.manage'))
const isAdmin = computed(() => roles.value.includes('admin') || roles.value.includes('owner'))
const zones = computed(() => [
  ...new Set([
    props.zone || 'UTC',
    form.value?.time_zone || 'UTC',
    Intl.DateTimeFormat().resolvedOptions().timeZone,
    'UTC',
    ...Intl.supportedValuesOf('timeZone'),
  ]),
])
const deleteTarget = shallowRef<GlobalEvent>()
const deletionAbort = new AbortController()
onScopeDispose(() => deletionAbort.abort())
const deletionCtx = computed(() =>
  portal && session.value
    ? { client: portal, session: session.value, signal: deletionAbort.signal }
    : undefined,
)
function onEventDeleted() {
  deleteTarget.value = undefined
  notice.value = 'Veranstaltung endgültig gelöscht.'
  reload()
  emit('changed')
}
const query = ref(''),
  filter = ref(''),
  statusFilter = ref<'all' | 'published' | 'draft' | 'archived'>('all')
const pages = shallowRef<Cursor[]>([])
const selectedIds = shallowRef<string[]>([])
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => JSON.stringify([props.from, props.to, query.value, pages.value.at(-1)]),
  (ctx) =>
    managedEvents(
      { ...ctx, permissions: permissions.value },
      props.from,
      props.to,
      query.value,
      pages.value.at(-1),
    ),
  { cacheKey: 'agenda:events' },
)
const selected = shallowRef<GlobalEvent>()
const mode = ref<EventAction | 'invite'>()
const form = ref<EventForm>()
const invalid = ref(false)
let pending: string | undefined
const labels = {
  save: 'Veranstaltung speichern',
  publish: 'Veröffentlichen',
  unpublish: 'Veröffentlichung zurücknehmen',
  archive: 'Archivieren',
  recover: 'Wiederherstellen',
}
const filteredItems = computed(() => {
  const term = filter.value.trim().toLocaleLowerCase('de')
  return (value.value?.items ?? []).filter((row) => {
    if (statusFilter.value === 'archived' && !row.archived_at) return false
    if (statusFilter.value === 'published' && (row.archived_at || !row.published)) return false
    if (statusFilter.value === 'draft' && (row.archived_at || row.published)) return false
    if (!term) return true
    return row.title.toLocaleLowerCase('de').includes(term)
  })
})
const selectedRows = computed(() => {
  const idSet = new Set(selectedIds.value)
  return filteredItems.value.filter((row) => idSet.has(row.id))
})
const bulkPublishable = computed(() => selectedRows.value.filter((row) => !row.archived_at && !row.published))
const bulkUnpublishable = computed(() =>
  selectedRows.value.filter((row) => !row.archived_at && row.published),
)
const bulkArchivable = computed(() => selectedRows.value.filter((row) => !row.archived_at))
const bulkRecoverable = computed(() => selectedRows.value.filter((row) => Boolean(row.archived_at)))
const confirmBulkAction = ref<'archive' | 'unpublish' | null>(null)
const confirmBulkTargets = computed(() =>
  confirmBulkAction.value === 'unpublish'
    ? bulkUnpublishable.value
    : confirmBulkAction.value === 'archive'
      ? bulkArchivable.value
      : [],
)
watch(filteredItems, (visible) => {
  const valid = new Set(visible.map((row) => row.id))
  const pruned = selectedIds.value.filter((id) => valid.has(id))
  if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
})
function choose(action?: typeof mode.value, item?: GlobalEvent) {
  pending = undefined
  mode.value = action
  selected.value = item
  invalid.value = false
  form.value = action === 'save' ? eventForm(props.day, props.zone, item) : undefined
}
watch(value, () => {
  choose()
  selectedIds.value = []
})
function search() {
  pages.value = []
  query.value = filter.value.trim()
}
function resetFilters() {
  filter.value = ''
  query.value = ''
  statusFilter.value = 'all'
  pages.value = []
}
function toggleSelect(id: string, checked: boolean) {
  selectedIds.value = checked
    ? selectedIds.value.includes(id)
      ? selectedIds.value
      : [...selectedIds.value, id]
    : selectedIds.value.filter((item) => item !== id)
}
function selectAllVisible() {
  selectedIds.value = filteredItems.value.map((row) => row.id)
}
function clearSelection() {
  selectedIds.value = []
}
function escapeIcs(valueText: string): string {
  return valueText
    .replaceAll('\\', '\\\\')
    .replaceAll(';', '\\;')
    .replaceAll(',', '\\,')
    .replace(/\r?\n/g, '\\n')
}
function toIcsStamp(iso: string): string {
  return new Date(iso)
    .toISOString()
    .replace(/[-:]/g, '')
    .replace(/\.\d{3}Z$/, 'Z')
}
function exportEventsCsv(onlySelected = false) {
  const list = onlySelected ? selectedRows.value : filteredItems.value
  if (!list.length) return
  downloadCsv(
    onlySelected ? 'luminovia-veranstaltungen-auswahl.csv' : 'luminovia-veranstaltungen.csv',
    ['Titel', 'Status', 'Beginn', 'Ende', 'Zeitzone', 'Link'],
    list.map((row) => [
      row.title,
      row.archived_at ? 'Archiviert' : row.published ? 'Veröffentlicht' : 'Entwurf',
      courseTime(row.starts_at, row.time_zone),
      courseTime(row.ends_at, row.time_zone),
      row.time_zone,
      row.link_url ?? '',
    ]),
  )
}
function exportEventsIcs(onlySelected = false) {
  const list = onlySelected ? selectedRows.value : filteredItems.value
  if (!list.length) return
  const lines = [
    'BEGIN:VCALENDAR',
    'VERSION:2.0',
    'PRODID:-//Luminovia//Portal Events//DE',
    ...list.flatMap((row) => [
      'BEGIN:VEVENT',
      `UID:${row.id}@luminovia`,
      `DTSTAMP:${toIcsStamp(new Date().toISOString())}`,
      `DTSTART:${toIcsStamp(row.starts_at)}`,
      `DTEND:${toIcsStamp(row.ends_at)}`,
      `SUMMARY:${escapeIcs(row.title)}`,
      ...(row.description ? [`DESCRIPTION:${escapeIcs(row.description)}`] : []),
      ...(row.link_url ? [`URL:${escapeIcs(row.link_url)}`] : []),
      'END:VEVENT',
    ]),
    'END:VCALENDAR',
  ]
  saveBlob(
    new Blob([lines.join('\r\n')], { type: 'text/calendar;charset=utf-8' }),
    onlySelected ? 'luminovia-veranstaltungen-auswahl.ics' : 'luminovia-veranstaltungen.ics',
  )
}
async function runBulk(action: Exclude<EventAction, 'save'>) {
  const targets =
    action === 'publish'
      ? bulkPublishable.value
      : action === 'unpublish'
        ? bulkUnpublishable.value
        : action === 'archive'
          ? bulkArchivable.value
          : bulkRecoverable.value
  if (!targets.length || busy.value || warning.value) return
  let ok = 0
  let failed = 0
  await save(async (ctx) => {
    for (const row of targets) {
      if (ctx.signal.aborted) return
      try {
        await changeEvent({ ...ctx, permissions: permissions.value }, row, action, crypto.randomUUID())
        ok++
      } catch {
        failed++
      }
    }
    if (!ctx.signal.aborted && ok > 0) emit('changed')
    if (failed > 0) throw new Error(`${ok} aktualisiert, ${failed} fehlgeschlagen.`)
  })
  if (!warning.value) {
    notice.value = `${ok} Veranstaltung(en) aktualisiert.`
    selectedIds.value = []
  }
}
async function submit() {
  const action = mode.value
  if (!action || action === 'invite' || busy.value || warning.value) return
  if (form.value)
    try {
      eventPayload(form.value, selected.value)
    } catch {
      invalid.value = true
      return
    }
  const request = (pending ??= crypto.randomUUID())
  await save((ctx) =>
    changeEvent({ ...ctx, permissions: permissions.value }, selected.value, action, request, form.value),
  )
  if (notice.value) emit('changed')
}
function replay() {
  if (!pending || busy.value) return
  warning.value = ''
  void submit()
}
</script>
<template>
  <div class="grid gap-3 text-sm">
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <Button v-if="warning && pending" variant="outline" @click="replay">Unverändert erneut senden</Button>
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-3">
      <template v-if="mode">
        <Button variant="ghost" @click="choose()">Zur Veranstaltungsübersicht</Button>
        <h3 v-if="selected" class="wrap-anywhere font-semibold">{{ selected.title }}</h3>
        <AgendaInvites v-if="mode === 'invite'" :event="selected" />
        <form v-else class="grid min-w-0 gap-3" @submit.prevent="submit">
          <template v-if="form">
            <label>Titel<Input v-model="form.title" required maxlength="200" /></label>
            <label>Beschreibung<Textarea v-model="form.description" maxlength="8000" /></label>
            <label>HTTPS-Link<Input v-model="form.link_url" type="url" maxlength="2000" /></label>
            <label
              >Zeitzone
              <Select v-model="form.time_zone" required>
                <option v-for="name in zones" :key="name" :value="name">{{ name }}</option>
              </Select>
            </label>
            <label>Beginn<Input v-model="form.starts_at" type="datetime-local" required /></label>
            <label>Ende<Input v-model="form.ends_at" type="datetime-local" required /></label>
            <Alert v-if="invalid" tone="destructive">Bitte Titel, Link und Zeitangaben prüfen.</Alert>
          </template>
          <p v-else>Diese Aktion für die gesamte Veranstaltung bestätigen?</p>
          <Button type="submit">{{ labels[mode] }}</Button>
        </form>
      </template>
      <template v-else>
        <Button @click="choose('save')">Veranstaltung anlegen</Button>
        <form class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto_auto] sm:items-end" @submit.prevent="search">
          <label class="grid gap-1"
            >{{
              props.to.getTime() - props.from.getTime() > 10 * 86_400_000
                ? 'Veranstaltungen in diesem Monat'
                : 'Veranstaltungen dieser Woche'
            }}
            <SearchField
              v-model="filter"
              label="Veranstaltungen durchsuchen"
              placeholder="Titel suchen …"
              maxlength="100"
            />
          </label>
          <Select v-model="statusFilter" aria-label="Status filtern">
            <option value="all">Alle Status</option>
            <option value="published">Veröffentlicht</option>
            <option value="draft">Entwurf</option>
            <option value="archived">Archiviert</option>
          </Select>
          <Button type="submit" variant="outline">Suchen</Button>
        </form>
        <div
          v-if="filter.trim() || query || statusFilter !== 'all'"
          class="flex flex-wrap items-center gap-1.5"
        >
          <Button
            v-if="filter.trim() || query"
            size="sm"
            variant="secondary"
            shape="pill"
            class="h-7 gap-1 px-2.5 text-xs"
            @click="((filter = ''), (query = ''))"
          >
            Suche: {{ filter.trim() || query }}
            <X class="size-3" aria-hidden="true" />
          </Button>
          <Button
            v-if="statusFilter !== 'all'"
            size="sm"
            variant="secondary"
            shape="pill"
            class="h-7 gap-1 px-2.5 text-xs"
            @click="statusFilter = 'all'"
          >
            Status:
            {{
              statusFilter === 'published'
                ? 'Veröffentlicht'
                : statusFilter === 'draft'
                  ? 'Entwurf'
                  : 'Archiviert'
            }}
            <X class="size-3" aria-hidden="true" />
          </Button>
          <Button
            v-if="(filter.trim() || query) && statusFilter !== 'all'"
            size="sm"
            variant="ghost"
            shape="pill"
            class="h-7 px-2.5 text-xs"
            @click="resetFilters"
          >
            Zurücksetzen
          </Button>
        </div>
        <div
          v-if="filteredItems.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/70 bg-surface-muted/30 px-3 py-2 text-xs"
          role="region"
          aria-label="Sammelaktionen für Veranstaltungen"
        >
          <span class="font-medium text-muted-foreground tabular-nums"
            >{{ selectedIds.length }} ausgewählt</span
          >
          <Button size="sm" variant="outline" shape="pill" @click="selectAllVisible">Alle auswählen</Button>
          <Button v-if="selectedIds.length" size="sm" variant="ghost" shape="pill" @click="clearSelection">
            Auswahl aufheben
          </Button>
          <Button size="sm" variant="outline" shape="pill" @click="exportEventsCsv(selectedIds.length > 0)">
            <Download class="size-3.5" aria-hidden="true" />
            {{ selectedIds.length ? `CSV (${selectedIds.length})` : 'CSV' }}
          </Button>
          <Button size="sm" variant="outline" shape="pill" @click="exportEventsIcs(selectedIds.length > 0)">
            <Download class="size-3.5" aria-hidden="true" />
            {{ selectedIds.length ? `ICS (${selectedIds.length})` : 'ICS' }}
          </Button>
          <template v-if="selectedIds.length">
            <Button
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="!bulkPublishable.length"
              @click="runBulk('publish')"
            >
              Veröffentlichen ({{ bulkPublishable.length }})
            </Button>
            <Button
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="!bulkUnpublishable.length"
              @click="confirmBulkAction = 'unpublish'"
            >
              Zurücknehmen ({{ bulkUnpublishable.length }})
            </Button>
            <Button
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="!bulkArchivable.length"
              @click="confirmBulkAction = 'archive'"
            >
              Archivieren ({{ bulkArchivable.length }})
            </Button>
            <Button
              v-if="bulkRecoverable.length"
              size="sm"
              variant="outline"
              shape="pill"
              @click="runBulk('recover')"
            >
              Wiederherstellen ({{ bulkRecoverable.length }})
            </Button>
          </template>
        </div>
        <p v-if="!filteredItems.length">Keine passenden Veranstaltungen.</p>
        <article v-for="row in filteredItems" :key="row.id" class="grid gap-2 border-t pt-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex min-w-0 items-center gap-2">
              <Checkbox
                class="min-h-6 shrink-0 gap-0"
                :model-value="selectedIds.includes(row.id)"
                :aria-label="row.title + ' auswählen'"
                @update:model-value="toggleSelect(row.id, Boolean($event))"
              />
              <h3 class="wrap-anywhere font-semibold">{{ row.title }}</h3>
            </div>
            <Badge :variant="row.archived_at ? 'neutral' : row.published ? 'success' : 'secondary'">
              {{ row.archived_at ? 'Archiviert' : row.published ? 'Veröffentlicht' : 'Entwurf' }}
            </Badge>
          </div>
          <p class="tabular-nums text-muted-foreground">
            {{ courseTime(row.starts_at, row.time_zone) }} · {{ row.time_zone }}
          </p>
          <div class="flex flex-wrap gap-2">
            <Button v-if="row.archived_at" variant="outline" @click="choose('recover', row)"
              >Wiederherstellen</Button
            >
            <template v-else>
              <Button variant="outline" size="sm" @click="choose('save', row)">Bearbeiten</Button>
              <Button
                variant="outline"
                size="sm"
                @click="choose(row.published ? 'unpublish' : 'publish', row)"
                >{{ row.published ? 'Veröffentlichung zurücknehmen' : 'Veröffentlichen' }}</Button
              >
              <Button
                v-if="row.published && Date.parse(row.ends_at) > Date.now()"
                variant="outline"
                size="sm"
                @click="choose('invite', row)"
                >Einladungen verwalten</Button
              >
              <Button variant="ghost" size="sm" @click="choose('archive', row)">Archivieren</Button></template
            >
            <Button
              v-if="isAdmin && deletionCtx"
              variant="ghost"
              size="sm"
              class="text-danger hover:bg-danger/10"
              @click="deleteTarget = row"
            >
              <Trash2 class="size-4" aria-hidden="true" />
              Endgültig löschen
            </Button>
          </div>
        </article>
        <Button v-if="pages.length" variant="outline" @click="pages = pages.slice(0, -1)">Zurück</Button>
        <Button v-if="value.next_cursor" variant="outline" @click="pages = [...pages, value.next_cursor]"
          >Weiter</Button
        >
      </template>
    </fieldset>
    <Dialog
      v-if="confirmBulkAction"
      :open="!!confirmBulkAction"
      :title="
        confirmBulkAction === 'unpublish' ? 'Veröffentlichung zurücknehmen' : 'Veranstaltungen archivieren'
      "
      :description="`${confirmBulkTargets.length} ausgewählte Veranstaltung(en).`"
      @update:open="!$event && (confirmBulkAction = null)"
    >
      <div class="grid gap-3 text-sm">
        <p>
          {{
            confirmBulkAction === 'unpublish'
              ? `Möchtest du die Veröffentlichung für ${confirmBulkTargets.length} Veranstaltung(en) zurücknehmen?`
              : `Möchtest du ${confirmBulkTargets.length} Veranstaltung(en) archivieren?`
          }}
        </p>
        <ul
          class="max-h-40 space-y-1 overflow-y-auto rounded-lg border border-hairline/70 bg-surface-muted/40 p-2.5 text-xs"
        >
          <li v-for="row in confirmBulkTargets.slice(0, 8)" :key="row.id" class="truncate">
            {{ row.title }}
          </li>
          <li v-if="confirmBulkTargets.length > 8" class="text-muted-foreground">
            + {{ confirmBulkTargets.length - 8 }} weitere
          </li>
        </ul>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="busy" @click="confirmBulkAction = null">
            Abbrechen
          </Button>
          <Button
            :variant="confirmBulkAction === 'archive' ? 'destructive' : 'default'"
            shape="pill"
            :disabled="busy || !confirmBulkTargets.length"
            @click="
              () => {
                const action = confirmBulkAction
                confirmBulkAction = null
                if (action) void runBulk(action)
              }
            "
          >
            {{ confirmBulkAction === 'unpublish' ? 'Zurücknehmen bestätigen' : 'Archivieren bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
    <PermanentDeletionDialog
      v-if="deleteTarget && deletionCtx"
      :open="!!deleteTarget"
      :ctx="deletionCtx"
      kind="global_event"
      :target-id="deleteTarget.id"
      :target-label="deleteTarget.title"
      @update:open="!$event && (deleteTarget = undefined)"
      @deleted="onEventDeleted"
    />
  </div>
</template>
