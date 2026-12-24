<script setup lang="ts">
import { BookOpen, Building2, Download, FileJson, Filter, MoreHorizontal, UserCheck } from 'lucide-vue-next'
import { useRoute, useRouter } from '#app'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { z } from 'zod'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CasePagination from '~/components/molecules/CasePagination.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
import Label from '~/components/ui/Label.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import {
  fetchDirectory,
  fetchEnquiries,
  nextEnquiryStatuses,
  statuses,
  type Cursor,
  type EnquiryContext,
} from '~/lib/enquiry-desk'
import { shortInstant } from '~/lib/review-command'

const EnquiryDetail = defineAsyncComponent(() => import('~/components/templates/EnquiryDetail.vue'))

const mobileNavItems: MenuActionItem[] = [
  { key: '/courses', label: 'Kurse', icon: BookOpen },
  { key: '/companies', label: 'Unternehmen / Self-Service', icon: Building2 },
  { key: '/courses/exchange', label: 'Kursimport & Export', icon: FileJson },
]

const route = useRoute()
const router = useRouter()
const id = computed(() => String(route.params.id || ''))
const { permissions, session } = usePortalAuth()
const actorId = computed(() => session.value?.user.id ?? '')
const permitted = computed(() => permissions.value.includes('organisations.manage'))
const invalidId = computed(() => Boolean(id.value && !z.uuid().safeParse(id.value).success))
const { request, online, refresh } = useScopedRpc(() => permitted.value && !id.value)
const term = ref('')
const sortBy = ref<'newest' | 'oldest' | 'updated' | 'company'>('newest')
const unassignedOnly = ref(false)
const filter = shallowRef({ term: '', status: '', pages: [null] as Cursor[] })
const page = computed(() => filter.value.pages.length)
const selectedIds = shallowRef<string[]>([])
const directory = shallowRef<EnquiryContext>()
const bulkMode = ref<'assign' | 'status' | 'note' | null>(null)
const bulkAssignee = ref('')
const bulkStatus = ref('')
const bulkReason = ref('')
const bulkNote = ref('')
const bulkBusy = ref(false)
const bulkNotice = ref('')
const bulkError = ref('')
const assigningId = ref('')
let searchTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => {
  if (searchTimer) clearTimeout(searchTimer)
})

watch(
  request,
  () => {
    if (searchTimer) clearTimeout(searchTimer)
    term.value = ''
    sortBy.value = 'newest'
    unassignedOnly.value = false
    filter.value = { term: '', status: '', pages: [null] }
    selectedIds.value = []
    directory.value = undefined
    bulkMode.value = null
    bulkNote.value = ''
    bulkNotice.value = bulkError.value = ''
    assigningId.value = ''
  },
  { flush: 'sync' },
)

watch(term, (next) => {
  if (searchTimer) clearTimeout(searchTimer)
  const trimmed = next.trim()
  if (trimmed === filter.value.term) return
  if (!trimmed) {
    filter.value = { term: '', status: filter.value.status, pages: [null] }
    return
  }
  searchTimer = setTimeout(() => {
    if (filter.value.term !== trimmed) {
      filter.value = { term: trimmed, status: filter.value.status, pages: [null] }
    }
  }, 250)
})

const {
  value: inbox,
  state,
  reload,
} = useScopedRead(
  request,
  () => (id.value ? '' : JSON.stringify(filter.value)),
  (rpc) =>
    fetchEnquiries(rpc, {
      term: filter.value.term,
      status: filter.value.status,
      cursor: filter.value.pages.at(-1) ?? null,
    }),
  0,
  { cacheKey: 'enquiries:inbox' },
)

const unassignedCount = computed(
  () => (inbox.value?.items ?? []).filter((row) => !row.responsible_name).length,
)
const visibleItems = computed(() => {
  const rows = (inbox.value?.items ?? []).filter((row) => !unassignedOnly.value || !row.responsible_name)
  const sorted = [...rows]
  if (sortBy.value === 'oldest') {
    sorted.sort((a, b) => Date.parse(a.received_at) - Date.parse(b.received_at))
  } else if (sortBy.value === 'updated') {
    sorted.sort((a, b) => Date.parse(b.updated_at) - Date.parse(a.updated_at))
  } else if (sortBy.value === 'company') {
    sorted.sort((a, b) => a.company_name.localeCompare(b.company_name, 'de'))
  } else {
    sorted.sort((a, b) => Date.parse(b.received_at) - Date.parse(a.received_at))
  }
  return sorted
})

watch(inbox, () => {
  selectedIds.value = []
})

watch(visibleItems, (items) => {
  if (!selectedIds.value.length) return
  const valid = new Set(items.map((row) => row.id))
  const next = selectedIds.value.filter((item) => valid.has(item))
  if (next.length !== selectedIds.value.length) selectedIds.value = next
})

function search(nextStatus = filter.value.status) {
  if (searchTimer) clearTimeout(searchTimer)
  const next = { term: term.value.trim(), status: nextStatus, pages: [null] }
  if (JSON.stringify(next) === JSON.stringify(filter.value)) reload()
  else filter.value = next
}

async function quickAssignSelf(row: { id: string; version: number }) {
  const rpc = request.value
  const uid = actorId.value
  if (!rpc || !uid || assigningId.value || bulkBusy.value) return
  assigningId.value = row.id
  bulkError.value = ''
  bulkNotice.value = ''
  try {
    await rpc('manage_enquiry', {
      p_enquiry_id: row.id,
      p_action: 'assign',
      p_payload: { user_id: uid },
      p_expected_version: row.version,
      p_request_id: crypto.randomUUID(),
    })
    bulkNotice.value = 'Anfrage dir zugewiesen.'
    reload()
  } catch {
    bulkError.value = 'Anfrage konnte nicht zugewiesen werden (ggf. veralteter Stand).'
  } finally {
    assigningId.value = ''
  }
}

function selectStatusChip(value: string) {
  search(value)
}

function turn(next: boolean) {
  const pages = filter.value.pages
  if ((next && !inbox.value?.next) || (!next && pages.length === 1)) return
  filter.value = { ...filter.value, pages: next ? [...pages, inbox.value!.next] : pages.slice(0, -1) }
}

function toggleSelect(rowId: string, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(rowId)) selectedIds.value = [...selectedIds.value, rowId]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== rowId)
  }
}

function selectAllVisible() {
  selectedIds.value = visibleItems.value.map((row) => row.id)
}

function clearSelection() {
  selectedIds.value = []
}

function exportTargets() {
  if (!selectedIds.value.length) return visibleItems.value
  const idSet = new Set(selectedIds.value)
  return visibleItems.value.filter((row) => idSet.has(row.id))
}

function exportEnquiriesCsv() {
  const items = exportTargets()
  if (!items.length) return
  downloadCsv(
    'luminovia-anfragen.csv',
    ['Unternehmen', 'Thema', 'Status', 'Zuständig', 'Eingegangen', 'Aktualisiert'],
    items.map((row) => [
      row.company_name,
      row.topic,
      statuses[row.status],
      row.responsible_name || 'Nicht zugewiesen',
      shortInstant(row.received_at),
      shortInstant(row.updated_at),
    ]),
  )
}

function exportEnquiriesJson() {
  const items = exportTargets()
  if (!items.length) return
  const payload = items.map((row) => ({
    id: row.id,
    company_name: row.company_name,
    topic: row.topic,
    status: row.status,
    status_label: statuses[row.status],
    responsible_name: row.responsible_name,
    version: row.version,
    received_at: row.received_at,
    updated_at: row.updated_at,
  }))
  saveBlob(
    new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' }),
    'luminovia-anfragen.json',
  )
}

async function openBulkAssign() {
  const rpc = request.value
  if (!rpc || !selectedIds.value.length) return
  bulkError.value = ''
  bulkNotice.value = ''
  bulkAssignee.value = ''
  bulkMode.value = 'assign'
  if (!directory.value) {
    bulkBusy.value = true
    try {
      directory.value = await fetchDirectory(rpc)
    } catch {
      bulkError.value = 'Mitarbeitendenliste konnte nicht geladen werden.'
    } finally {
      bulkBusy.value = false
    }
  }
}

function openBulkStatus() {
  if (!selectedIds.value.length) return
  bulkError.value = ''
  bulkNotice.value = ''
  bulkStatus.value = ''
  bulkReason.value = ''
  bulkMode.value = 'status'
}

function openBulkNote() {
  if (!selectedIds.value.length) return
  bulkError.value = ''
  bulkNotice.value = ''
  bulkNote.value = ''
  bulkMode.value = 'note'
}

const commonNextStatuses = computed(() => {
  const items = visibleItems.value
  const idSet = new Set(selectedIds.value)
  const selectedRows = items.filter((row) => idSet.has(row.id))
  if (!selectedRows.length) return []
  const first = nextEnquiryStatuses(selectedRows[0]!.status)
  return first.filter((candidate) =>
    selectedRows.every((row) => nextEnquiryStatuses(row.status).some((item) => item === candidate)),
  )
})

async function submitBulkTriage() {
  const rpc = request.value
  const items = visibleItems.value
  const mode = bulkMode.value
  if (!rpc || !mode || bulkBusy.value) return
  const idSet = new Set(selectedIds.value)
  const targets = items.filter((row) => idSet.has(row.id))
  if (!targets.length) return
  if (mode === 'status') {
    const reason = bulkReason.value.trim()
    if (!bulkStatus.value || !reason || reason.length > 4000) {
      bulkError.value = 'Bitte Zielstatus und Begründung (1–4000 Zeichen) angeben.'
      return
    }
  } else if (mode === 'note') {
    const note = bulkNote.value.trim()
    if (!note || note.length > 4000) {
      bulkError.value = 'Bitte eine Notiz (1–4000 Zeichen) eingeben.'
      return
    }
  }
  bulkBusy.value = true
  bulkError.value = ''
  bulkNotice.value = ''
  let ok = 0
  let failed = 0
  try {
    for (const row of targets) {
      try {
        if (mode === 'assign') {
          await rpc('manage_enquiry', {
            p_enquiry_id: row.id,
            p_action: 'assign',
            p_payload: { user_id: bulkAssignee.value },
            p_expected_version: row.version,
            p_request_id: crypto.randomUUID(),
          })
        } else if (mode === 'note') {
          await rpc('manage_enquiry', {
            p_enquiry_id: row.id,
            p_action: 'note',
            p_payload: { note: bulkNote.value.trim() },
            p_expected_version: row.version,
            p_request_id: crypto.randomUUID(),
          })
        } else {
          await rpc('manage_enquiry', {
            p_enquiry_id: row.id,
            p_action: 'status',
            p_payload: { status: bulkStatus.value, reason: bulkReason.value.trim() },
            p_expected_version: row.version,
            p_request_id: crypto.randomUUID(),
          })
        }
        ok++
      } catch {
        failed++
      }
    }
    bulkMode.value = null
    bulkNote.value = ''
    selectedIds.value = []
    if (ok) bulkNotice.value = `${ok} Anfrage(n) aktualisiert.`
    if (failed) {
      bulkError.value = `${failed} Anfrage(n) konnten nicht aktualisiert werden (ggf. veralteter Stand oder ungültiger Statuswechsel).`
    }
    reload()
  } finally {
    bulkBusy.value = false
  }
}

function statusVariant(value: keyof typeof statuses) {
  if (value === 'converted') return 'success'
  if (value === 'closed') return 'secondary'
  if (value === 'reviewing') return 'info'
  return 'warning'
}
</script>

<template>
  <AsyncState v-if="!permitted || invalidId" state="denied" />
  <EnquiryDetail v-else-if="id" :id="id" />
  <div v-else class="grid gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      eyebrow="Kundenanfragen"
      title="Anfragen-Posteingang"
      description="Neue Schulungsanfragen sichten, zuweisen und in Kursentwürfe überführen. Unternehmen können Kurse und JSON-Daten auch selbst über Kurse bzw. Kursimport hochladen."
    >
      <template #actions>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="!visibleItems.length"
          @click="exportEnquiriesCsv"
        >
          <Download class="size-4" aria-hidden="true" />
          {{ selectedIds.length ? `Auswahl als CSV (${selectedIds.length})` : 'CSV exportieren' }}
        </Button>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="!visibleItems.length"
          @click="exportEnquiriesJson"
        >
          <Download class="size-4" aria-hidden="true" />
          {{ selectedIds.length ? `Auswahl als JSON (${selectedIds.length})` : 'JSON exportieren' }}
        </Button>
        <DropdownMenu label="Weitere Bereiche" :items="mobileNavItems" @select="router.push($event)">
          <template #trigger>
            <Button variant="outline" size="sm" shape="pill" class="sm:hidden">
              <MoreHorizontal class="size-4" aria-hidden="true" />
              Mehr
            </Button>
          </template>
        </DropdownMenu>
        <Button variant="outline" size="sm" shape="pill" class="hidden sm:inline-flex" as-child>
          <RouterLink to="/courses">
            <BookOpen class="size-4" aria-hidden="true" />
            Kurse
          </RouterLink>
        </Button>
        <Button variant="outline" size="sm" shape="pill" class="hidden sm:inline-flex" as-child>
          <RouterLink to="/companies">
            <Building2 class="size-4" aria-hidden="true" />
            Unternehmen / Self-Service
          </RouterLink>
        </Button>
        <Button variant="outline" size="sm" shape="pill" class="hidden sm:inline-flex" as-child>
          <RouterLink to="/courses/exchange">
            <FileJson class="size-4" aria-hidden="true" />
            Kursimport &amp; Export
          </RouterLink>
        </Button>
      </template>
    </PageHeader>
    <Card accent="blue" class="space-y-3 rounded-2xl">
      <form
        role="search"
        class="grid items-end gap-3 md:grid-cols-[minmax(0,1fr)_minmax(12rem,16rem)_auto]"
        @submit.prevent="search()"
      >
        <FieldLabel label="Unternehmen oder Thema">
          <SearchField v-model="term" label="Unternehmen oder Thema" maxlength="200" autocomplete="off" />
        </FieldLabel>
        <FieldLabel label="Sortierung">
          <Select v-model="sortBy" aria-label="Sortierung">
            <option value="newest">Neueste zuerst</option>
            <option value="oldest">Älteste zuerst</option>
            <option value="updated">Zuletzt aktualisiert</option>
            <option value="company">Unternehmen (A–Z)</option>
          </Select>
        </FieldLabel>
        <Button type="submit" shape="pill" :disabled="!request"><Filter aria-hidden="true" />Filtern</Button>
      </form>
      <div role="group" aria-label="Status schnell filtern" class="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          size="sm"
          shape="pill"
          :variant="filter.status === '' ? 'tinted' : 'outline'"
          :aria-pressed="filter.status === ''"
          :disabled="!request"
          @click="selectStatusChip('')"
          >Alle</Button
        >
        <Button
          v-for="(label, key) in statuses"
          :key="key"
          type="button"
          size="sm"
          shape="pill"
          :variant="filter.status === key ? 'tinted' : 'outline'"
          :aria-pressed="filter.status === key"
          :disabled="!request"
          @click="selectStatusChip(key)"
          >{{ label }}</Button
        >
        <Button
          type="button"
          size="sm"
          shape="pill"
          :variant="unassignedOnly ? 'secondary' : 'outline'"
          :aria-pressed="unassignedOnly"
          @click="unassignedOnly = !unassignedOnly"
        >
          Nicht zugewiesen
          <span v-if="inbox" class="text-xs opacity-75 tabular-nums">{{ unassignedCount }}</span>
        </Button>
      </div>
    </Card>
    <Alert v-if="bulkNotice" tone="success">{{ bulkNotice }}</Alert>
    <Alert v-if="bulkError" tone="destructive">{{ bulkError }}</Alert>
    <AsyncState
      v-if="!online"
      state="unavailable"
      message="Anfragen sind nur online verfügbar."
      @retry="refresh"
    />
    <AsyncState v-else-if="!inbox" :state="state" @retry="reload" />
    <template v-else>
      <div
        v-if="visibleItems.length"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
        role="region"
        aria-label="Sammelaktionen für Anfragen"
      >
        <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
        <Button
          size="sm"
          variant="outline"
          shape="pill"
          :disabled="bulkBusy || selectedIds.length === visibleItems.length"
          @click="selectAllVisible"
        >
          Alle auswählen
        </Button>
        <Button
          v-if="selectedIds.length"
          size="sm"
          variant="ghost"
          shape="pill"
          :disabled="bulkBusy"
          @click="clearSelection"
        >
          Auswahl aufheben
        </Button>
        <template v-if="selectedIds.length">
          <Button size="sm" variant="outline" shape="pill" :disabled="bulkBusy" @click="openBulkAssign">
            Zuständigkeit setzen
          </Button>
          <Button size="sm" variant="outline" shape="pill" :disabled="bulkBusy" @click="openBulkStatus">
            Status ändern
          </Button>
          <Button size="sm" variant="outline" shape="pill" :disabled="bulkBusy" @click="openBulkNote">
            Notiz ergänzen
          </Button>
        </template>
      </div>
      <Card
        v-if="visibleItems.length"
        accent="lilac"
        class="divide-y divide-hairline/80 overflow-hidden rounded-2xl p-0"
      >
        <div
          v-for="row in visibleItems"
          :key="row.id"
          class="list-row-virtual flex items-center gap-2 px-4 transition-colors hover:bg-surface-muted/60"
        >
          <Checkbox
            class="shrink-0"
            :model-value="selectedIds.includes(row.id)"
            :disabled="bulkBusy"
            :aria-label="`${row.company_name} – ${row.topic} auswählen`"
            @update:model-value="toggleSelect(row.id, Boolean($event))"
          />
          <RouterLink
            :to="'/enquiries/' + row.id"
            class="flex min-w-0 flex-1 flex-wrap justify-between gap-3 py-4"
          >
            <div class="grid min-w-0 gap-1 wrap-anywhere">
              <p class="text-sm text-muted-foreground">{{ row.company_name }}</p>
              <strong>{{ row.topic }}</strong>
              <span class="text-sm text-muted-foreground">{{
                row.responsible_name || 'Nicht zugewiesen'
              }}</span>
            </div>
            <div class="flex flex-col items-start gap-1 sm:items-end">
              <Badge :variant="statusVariant(row.status)">{{ statuses[row.status] }}</Badge>
              <time class="text-sm text-muted-foreground tabular-nums" :datetime="row.received_at">{{
                shortInstant(row.received_at)
              }}</time>
            </div>
          </RouterLink>
          <Button
            v-if="!row.responsible_name && actorId"
            type="button"
            variant="tinted"
            size="sm"
            shape="pill"
            class="shrink-0"
            :disabled="assigningId === row.id || bulkBusy"
            @click="quickAssignSelf(row)"
          >
            <UserCheck class="size-3.5" aria-hidden="true" />
            <span class="hidden sm:inline">Mir zuweisen</span>
          </Button>
        </div>
      </Card>
      <AsyncState
        v-else
        state="empty"
        :message="
          unassignedOnly ? 'Keine nicht zugewiesenen Anfragen auf dieser Seite.' : 'Keine passenden Anfragen.'
        "
      />
      <CasePagination :page="page" :more="!!inbox.next" @previous="turn(false)" @next="turn(true)" />
    </template>
    <Dialog
      v-if="bulkMode"
      :open="!!bulkMode"
      :title="
        bulkMode === 'assign'
          ? 'Zuständigkeit für Auswahl setzen'
          : bulkMode === 'note'
            ? 'Notiz für Auswahl ergänzen'
            : 'Status für Auswahl ändern'
      "
      :description="`${selectedIds.length} ausgewählte Anfragen.`"
      @update:open="!$event && !bulkBusy && (bulkMode = null)"
    >
      <form class="grid gap-3 text-sm" @submit.prevent="submitBulkTriage">
        <template v-if="bulkMode === 'assign'">
          <Label for="bulk-enquiry-assignee">Zuständige Person</Label>
          <Select id="bulk-enquiry-assignee" v-model="bulkAssignee" :disabled="bulkBusy">
            <option value="">Nicht zugewiesen</option>
            <option v-for="person in directory?.staff ?? []" :key="person.id" :value="person.id">
              {{ person.label }}
            </option>
          </Select>
        </template>
        <template v-else-if="bulkMode === 'note'">
          <div class="grid gap-1.5">
            <Label for="bulk-enquiry-note">Interne Notiz</Label>
            <Textarea
              id="bulk-enquiry-note"
              v-model="bulkNote"
              rows="4"
              maxlength="4000"
              required
              :disabled="bulkBusy"
            />
          </div>
        </template>
        <template v-else>
          <Alert v-if="!commonNextStatuses.length" tone="warning">
            Die ausgewählten Anfragen haben keinen gemeinsamen gültigen Zielstatus. Bitte wähle Anfragen mit
            kompatiblem Status.
          </Alert>
          <template v-else>
            <div class="grid gap-1.5">
              <Label for="bulk-enquiry-status">Zielstatus</Label>
              <Select id="bulk-enquiry-status" v-model="bulkStatus" required :disabled="bulkBusy">
                <option value="">Status auswählen</option>
                <option v-for="nextStatus in commonNextStatuses" :key="nextStatus" :value="nextStatus">
                  {{ statuses[nextStatus] }}
                </option>
              </Select>
            </div>
            <div class="grid gap-1.5">
              <Label for="bulk-enquiry-reason">Begründung</Label>
              <Textarea
                id="bulk-enquiry-reason"
                v-model="bulkReason"
                rows="3"
                maxlength="4000"
                required
                :disabled="bulkBusy"
              />
            </div>
          </template>
        </template>
        <Alert v-if="bulkError" tone="destructive">{{ bulkError }}</Alert>
        <div class="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" shape="pill" :disabled="bulkBusy" @click="bulkMode = null">
            Abbrechen
          </Button>
          <Button
            v-if="bulkMode !== 'status' || commonNextStatuses.length"
            type="submit"
            shape="pill"
            :disabled="
              bulkBusy ||
              (bulkMode === 'status' && (!bulkStatus || !bulkReason.trim())) ||
              (bulkMode === 'note' && !bulkNote.trim())
            "
          >
            {{ bulkBusy ? 'Wird gespeichert …' : 'Übernehmen' }}
          </Button>
        </div>
      </form>
    </Dialog>
  </div>
</template>
