<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useNotices, useNoticeRevision } from '~/composables/useNotices'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  actions,
  adminNotices,
  noticeDetail,
  noticeCommand,
  sendNotice,
  states,
  type NoticeChange,
  type AnnouncementSummary,
  type AdminAnnouncement,
  type AnnouncementCursor,
} from '~/lib/announcements'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import { requestKey, type Attempt } from '~/lib/request-key'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AnnouncementAdminFilterBar from '~/components/molecules/AnnouncementAdminFilterBar.vue'
import AnnouncementAdminCard from '~/components/molecules/AnnouncementAdminCard.vue'
import { safeRandomUuid } from '~/lib/random-uuid'

const AnnouncementEditor = defineAsyncComponent(() => import('~/components/organisms/AnnouncementEditor.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const client = usePortal()
const { session } = usePortalAuth()
const { request, online, failed, allowed, retry } = useNotices(true)
const revision = useNoticeRevision()
const page = shallowRef<Awaited<ReturnType<typeof adminNotices>>>()
const source = shallowRef<AdminAnnouncement>()
const duplicateDraft = shallowRef<AdminAnnouncement>()
const cursors = shallowRef<AnnouncementCursor[]>([])
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const filter = ref('')
const state = ref('')
const search = ref('')
const selected = ref('')
const onlyOpenDrafts = ref(false)
const status = ref<'unavailable' | 'denied' | 'loading'>('loading')
const action = ref<NoticeChange['action']>()
const bulkAction = ref<'publish' | 'archive' | 'recover'>()
const deleteQueue = shallowRef<AnnouncementSummary[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
const deleteSkipped = ref(0)
const error = ref('')
const success = ref('')
const busy = ref(false)
let run = 0
let attempt: Attempt | undefined
let advancingDelete = false
let deleteAbort = new AbortController()
let deleteAllowed: boolean | undefined
const canDeleteAnnouncements = ref(false)

const deleteCtx = computed<DeletionContext | undefined>(() =>
  client && session.value ? { client, session: session.value, signal: deleteAbort.signal } : undefined,
)
const activeDeleteTarget = computed(() => deleteQueue.value[0])
const openDraftsCount = computed(() => (page.value?.items ?? []).filter((row) => row.has_draft).length)
const visibleRows = computed(() =>
  (page.value?.items ?? []).filter((row) => !onlyOpenDrafts.value || row.has_draft),
)
const selectedRows = computed(() => visibleRows.value.filter((row) => selectedIds.value.has(row.id)))
const allSelected = computed(
  () => !!visibleRows.value.length && visibleRows.value.every((row) => selectedIds.value.has(row.id)),
)
const publishableSelected = computed(() =>
  selectedRows.value.filter((row) => row.state !== 'archived' && row.has_draft),
)
const archivableSelected = computed(() => selectedRows.value.filter((row) => row.state !== 'archived'))
const recoverableSelected = computed(() => selectedRows.value.filter((row) => row.state === 'archived'))
const bulkTargets = computed(() => {
  if (bulkAction.value === 'publish') return publishableSelected.value
  if (bulkAction.value === 'archive') return archivableSelected.value
  if (bulkAction.value === 'recover') return recoverableSelected.value
  return []
})

watch(visibleRows, (rows) => {
  if (!selectedIds.value.size) return
  const valid = new Set(rows.map((row) => row.id))
  const next = new Set([...selectedIds.value].filter((id) => valid.has(id)))
  if (next.size !== selectedIds.value.size) selectedIds.value = next
})

onScopeDispose(() => deleteAbort.abort())

function reset() {
  action.value = undefined
  attempt = undefined
  source.value = undefined
  duplicateDraft.value = undefined
  error.value = ''
}

function toggleSelect(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

function selectAll() {
  selectedIds.value = new Set(visibleRows.value.map((row) => row.id))
}

function clearSelection() {
  selectedIds.value = new Set()
}

function exportTargets() {
  return selectedRows.value.length ? selectedRows.value : visibleRows.value
}

function exportCsv() {
  const targets = exportTargets()
  if (!targets.length) return
  downloadCsv(
    'ankuendigungen.csv',
    ['ID', 'Titel (DE)', 'Titel (EN)', 'Status', 'Neuer Entwurf', 'Version', 'Aktualisiert am'],
    targets.map((row) => [
      row.id,
      row.title_de,
      row.title_en,
      states[row.state],
      row.has_draft ? 'Ja' : 'Nein',
      row.version,
      row.updated_at,
    ]),
  )
}

function exportJson() {
  const targets = exportTargets()
  if (!targets.length) return
  const payload = targets.map((row) => ({
    id: row.id,
    title_de: row.title_de,
    title_en: row.title_en,
    state: row.state,
    state_label: states[row.state],
    has_draft: row.has_draft,
    version: row.version,
    draft_revision_id: row.draft_revision_id,
    published_revision_id: row.published_revision_id,
    archived_at: row.archived_at,
    updated_at: row.updated_at,
  }))
  saveBlob(
    new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' }),
    'ankuendigungen.json',
  )
}

async function load() {
  const rpc = request.value
  const id = ++run
  reset()
  clearSelection()
  bulkAction.value = undefined
  page.value = undefined
  busy.value = false
  if (!rpc) {
    status.value = online.value ? 'denied' : 'unavailable'
    return
  }
  status.value = 'loading'
  try {
    const value = await adminNotices(rpc, allowed.value, filter.value, state.value, cursors.value.at(-1))
    if (run === id) page.value = value
  } catch (reason) {
    if (run === id && !failed(reason)) status.value = 'unavailable'
  }
}

watch(
  request,
  () => {
    deleteAbort.abort()
    deleteAbort = new AbortController()
    deleteAllowed = undefined
    canDeleteAnnouncements.value = false
    deleteQueue.value = []
    success.value = search.value = selected.value = filter.value = state.value = ''
    onlyOpenDrafts.value = false
    cursors.value = []
    const ctx = deleteCtx.value
    if (ctx) {
      void deletionAccess(ctx)
        .then((access) => {
          if (ctx.signal.aborted) return
          const allowedDelete = access.can_admin && access.kinds.includes('announcement')
          deleteAllowed = allowedDelete
          canDeleteAnnouncements.value = allowedDelete
        })
        .catch(() => {
          if (!ctx.signal.aborted) {
            deleteAllowed = false
            canDeleteAnnouncements.value = false
          }
        })
    }
    void load()
  },
  { immediate: true, flush: 'sync' },
)

function go(direction: number) {
  success.value = ''
  if (direction > 0 && page.value?.next_cursor) cursors.value = [...cursors.value, page.value.next_cursor]
  else if (direction < 0) cursors.value = cursors.value.slice(0, -1)
  else {
    state.value = selected.value
    filter.value = search.value
    cursors.value = []
  }
  void load()
}

async function open(mode: NoticeChange['action'], row?: AnnouncementSummary) {
  const rpc = request.value
  const id = run
  if (!rpc || busy.value) return
  reset()
  success.value = ''
  busy.value = true
  try {
    if (row) {
      const item = await noticeDetail(rpc, allowed.value, row)
      if (run !== id) return
      source.value = item
    }
    action.value = mode
  } catch (reason) {
    if (run === id && !failed(reason))
      error.value = 'Stand konnte nicht bestätigt werden. Bitte Liste neu laden.'
  } finally {
    if (run === id) busy.value = false
  }
}

async function duplicate(row: AnnouncementSummary) {
  const rpc = request.value
  const id = run
  if (!rpc || busy.value) return
  reset()
  success.value = ''
  busy.value = true
  try {
    const item = await noticeDetail(rpc, allowed.value, row)
    if (run !== id) return
    source.value = undefined
    duplicateDraft.value = {
      ...item,
      archived_at: null,
      draft: {
        ...item.draft,
        audience_roles: item.draft.audience_roles.filter((role) => role !== 'owner'),
      },
    }
    action.value = 'save'
  } catch (reason) {
    if (run === id && !failed(reason))
      error.value = 'Vorlage konnte nicht geladen werden. Bitte Liste neu laden.'
  } finally {
    if (run === id) busy.value = false
  }
}

async function confirmBulkAction() {
  const mode = bulkAction.value
  const targets = [...bulkTargets.value]
  const rpc = request.value
  const id = run
  if (!mode || !targets.length || !rpc || busy.value) return
  const skipped = selectedRows.value.length - targets.length
  bulkAction.value = undefined
  busy.value = true
  error.value = ''
  success.value = ''
  let done = 0
  let failedCount = 0
  let skippedDetail = skipped
  try {
    for (const row of targets) {
      if (run !== id) return
      try {
        const detail = await noticeDetail(rpc, allowed.value, row)
        if (run !== id) return
        const args = noticeCommand(allowed.value, { action: mode }, detail)
        await sendNotice(rpc, args, safeRandomUuid())
        done++
      } catch (reason) {
        if (
          reason instanceof Error &&
          (reason.message === 'invalid-window' || reason.message === 'announcement_denied')
        )
          skippedDetail++
        else failedCount++
      }
    }
    if (run !== id) return
    if (done) {
      revision.value++
      cursors.value = []
      await load()
      success.value = `${done} Ankündigung(en) aktualisiert${skippedDetail ? ` (${skippedDetail} übersprungen)` : ''}.`
    } else if (skippedDetail && !failedCount) {
      error.value =
        'Keine der ausgewählten Ankündigungen konnte mit diesem Status/Zeitraum aktualisiert werden.'
    }
    if (failedCount) error.value = `${failedCount} Ankündigung(en) konnten nicht aktualisiert werden.`
  } finally {
    if (run === id) busy.value = false
  }
}

async function requestPermanentDelete(rows: AnnouncementSummary[]) {
  const ctx = deleteCtx.value
  if (!ctx || !rows.length || busy.value) return
  error.value = ''
  success.value = ''
  if (deleteAllowed === undefined) {
    busy.value = true
    try {
      const access = await deletionAccess(ctx)
      if (ctx.signal.aborted) return
      deleteAllowed = access.can_admin && access.kinds.includes('announcement')
    } catch {
      if (!ctx.signal.aborted) deleteAllowed = false
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }
  if (!deleteAllowed) {
    error.value = 'Du hast keine Berechtigung für die endgültige Löschung von Ankündigungen.'
    return
  }
  deleteTotal.value = rows.length
  deleteDone.value = 0
  deleteSkipped.value = 0
  advancingDelete = false
  deleteQueue.value = [...rows]
}

function formatDeleteSummary(finished: number, skipped: number) {
  return skipped
    ? `${finished} Ankündigung(en) endgültig gelöscht (${skipped} übersprungen).`
    : `${finished} Ankündigung(en) endgültig gelöscht.`
}

function finishDeleteQueue() {
  const finished = deleteDone.value
  const skipped = deleteSkipped.value
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  deleteSkipped.value = 0
  advancingDelete = false
  if (finished || skipped) {
    cursors.value = []
    void load().then(() => {
      success.value = formatDeleteSummary(finished, skipped)
    })
  }
}

function onAnnouncementDeleted() {
  const current = deleteQueue.value[0]
  if (!current) return
  advancingDelete = true
  deleteDone.value++
  const next = new Set(selectedIds.value)
  next.delete(current.id)
  selectedIds.value = next
  const rest = deleteQueue.value.slice(1)
  deleteQueue.value = rest
  revision.value++
  if (!rest.length) finishDeleteQueue()
}

function onAnnouncementSkipped() {
  const current = deleteQueue.value[0]
  if (!current) return
  const rest = deleteQueue.value.slice(1)
  advancingDelete = false
  deleteSkipped.value++
  deleteQueue.value = rest
  if (!rest.length) finishDeleteQueue()
}

function onDeleteDialogOpen(open: boolean) {
  if (open) return
  if (advancingDelete) {
    advancingDelete = false
    return
  }
  finishDeleteQueue()
}

async function submit(change: NoticeChange) {
  const rpc = request.value
  const id = run
  if (!rpc || busy.value || action.value !== change.action) return
  busy.value = true
  error.value = ''
  try {
    const args = noticeCommand(allowed.value, change, source.value)
    attempt = requestKey(args, attempt)
    await sendNotice(rpc, args, attempt.key)
    if (run !== id) return
    revision.value++
    success.value = change.action === 'save' ? 'Entwurf gespeichert.' : 'Änderung bestätigt.'
    cursors.value = []
    await load()
  } catch (reason) {
    if (run === id && !failed(reason))
      error.value =
        reason instanceof Error && (reason.message === 'invalid-window' || reason.name === 'ZodError')
          ? 'Bitte Eingaben, Zeitzone und Zeitraum prüfen.'
          : 'Aktion fehlgeschlagen. Aktuellen Stand prüfen und erneut versuchen.'
  } finally {
    if (run === id) busy.value = false
  }
}
</script>
<template>
  <section class="mx-auto max-w-4xl space-y-4">
    <PageHeader :level="2" accent="peach" title="Ankündigungen verwalten">
      <template #actions>
        <UButton color="neutral" variant="outline" class="rounded-full" to="/announcements">Lesen</UButton>
        <UButton
          v-if="visibleRows.length"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="exportCsv"
          >{{ selectedIds.size ? `Auswahl als CSV (${selectedIds.size})` : 'CSV-Export' }}</UButton
        >
        <UButton
          v-if="visibleRows.length"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="exportJson"
          >{{ selectedIds.size ? `Auswahl als JSON (${selectedIds.size})` : 'JSON-Export' }}</UButton
        >
        <UButton
          v-if="page"
          color="primary"
          variant="solid"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy"
          @click="open('save')"
          >Neuer Entwurf</UButton
        >
      </template>
    </PageHeader>
    <AsyncState v-if="!page" :state="status" @retry="retry++" />
    <template v-else>
      <AnnouncementAdminFilterBar
        v-model:search="search"
        v-model:selected="selected"
        :busy="busy"
        @filter="go(0)"
      />
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          type="button"
          size="sm"
          class="rounded-full"
          color="neutral"
          :variant="onlyOpenDrafts ? 'soft' : 'outline'"
          :aria-pressed="onlyOpenDrafts"
          :disabled="busy"
          @click="onlyOpenDrafts = !onlyOpenDrafts"
        >
          Nur offene Entwürfe
          <span class="text-xs opacity-75 tabular-nums">{{ openDraftsCount }}</span>
        </UButton>
      </div>
      <div v-if="visibleRows.length" class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="!allSelected"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="selectAll"
          >Alle auswählen</UButton
        >
        <template v-if="selectedIds.size">
          <span class="text-sm text-muted tabular-nums">{{ selectedIds.size }} ausgewählt</span>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="busy || !publishableSelected.length"
            @click="bulkAction = 'publish'"
            >Auswahl veröffentlichen</UButton
          >
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="busy || !archivableSelected.length"
            @click="bulkAction = 'archive'"
            >Auswahl archivieren</UButton
          >
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="busy || !recoverableSelected.length"
            @click="bulkAction = 'recover'"
            >Auswahl wiederherstellen</UButton
          >
          <UButton
            v-if="canDeleteAnnouncements"
            color="error"
            variant="solid"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="requestPermanentDelete(selectedRows)"
            >Endgültig löschen</UButton
          >
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="clearSelection"
            >Auswahl leeren</UButton
          >
        </template>
      </div>
      <UAlert v-if="success" color="success" variant="subtle" role="status" :description="success" />
      <UAlert v-if="error && !action" color="error" variant="subtle" role="alert" :description="error" />
      <AsyncState
        v-if="!visibleRows.length"
        state="empty"
        :message="onlyOpenDrafts ? 'Keine offenen Entwürfe auf dieser Seite.' : undefined"
      />
      <AnnouncementAdminCard
        v-for="row in visibleRows"
        :key="row.id"
        :row="row"
        :busy="busy"
        :selected="selectedIds.has(row.id)"
        :can-delete="canDeleteAnnouncements"
        @toggle-select="toggleSelect"
        @open="open"
        @duplicate="duplicate"
        @permanent-delete="requestPermanentDelete([$event])"
      />
      <nav
        v-if="page.has_more || cursors.length"
        class="flex justify-between gap-2"
        aria-label="Ankündigungen"
      >
        <UButton
          :disabled="busy || !cursors.length"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="go(-1)"
          >Zurück</UButton
        ><UButton
          :disabled="busy || !page.next_cursor"
          color="primary"
          variant="solid"
          class="rounded-full"
          @click="go(1)"
          >Weiter</UButton
        >
      </nav>
      <UModal
        :open="!!action"
        :dismissible="!busy"
        :title="
          !action
            ? 'Ankündigung'
            : action === 'save'
              ? source
                ? 'Entwurf bearbeiten'
                : duplicateDraft
                  ? 'Entwurf duplizieren'
                  : 'Neuer Entwurf'
              : actions[action]
        "
        description="Inhalt, Sichtbarkeit und Veröffentlichung der Ankündigung bearbeiten."
        :ui="{
          content:
            'max-h-[92dvh] w-[min(52rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
          header: 'surface-hero tone-blue',
          body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
        }"
        @update:open="!$event && !busy && reset()"
      >
        <template #body>
          <template v-if="action">
            <AnnouncementEditor
              :source="duplicateDraft ?? source"
              :busy="busy"
              :action="action"
              @submit="submit"
            />
            <UAlert
              v-if="error"
              color="error"
              variant="subtle"
              role="alert"
              class="mt-4"
              :description="error"
            />
          </template>
        </template>
      </UModal>
      <UModal
        :open="!!bulkAction"
        :dismissible="!busy"
        :title="bulkAction ? actions[bulkAction] + '?' : ''"
        :description="
          bulkTargets.length +
          ' Ankündigung(en) werden aktualisiert.' +
          (selectedRows.length > bulkTargets.length
            ? ' ' + (selectedRows.length - bulkTargets.length) + ' unpassende Einträge werden übersprungen.'
            : '')
        "
        :ui="{
          content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
          header: 'surface-hero tone-blue',
          footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
        }"
        @update:open="(value: boolean) => !value && !busy && (bulkAction = undefined)"
      >
        <template #footer>
          <div class="flex w-full flex-wrap justify-end gap-2">
            <UButton color="neutral" variant="outline" :disabled="busy" @click="bulkAction = undefined"
              >Abbrechen</UButton
            >
            <UButton
              :color="bulkAction === 'archive' ? 'error' : 'primary'"
              variant="solid"
              :disabled="busy || !bulkTargets.length"
              @click="confirmBulkAction"
              >Bestätigen</UButton
            >
          </div>
        </template>
      </UModal>
      <PermanentDeletionDialog
        v-if="activeDeleteTarget && deleteCtx"
        :key="activeDeleteTarget.id"
        :open="true"
        :ctx="deleteCtx"
        kind="announcement"
        :target-id="activeDeleteTarget.id"
        :target-label="
          deleteTotal > 1
            ? `${deleteDone + deleteSkipped + 1} / ${deleteTotal}: ${activeDeleteTarget.title_de}`
            : activeDeleteTarget.title_de
        "
        :can-skip="deleteQueue.length > 1"
        @update:open="onDeleteDialogOpen"
        @deleted="onAnnouncementDeleted"
        @skip="onAnnouncementSkipped"
      />
    </template>
  </section>
</template>
