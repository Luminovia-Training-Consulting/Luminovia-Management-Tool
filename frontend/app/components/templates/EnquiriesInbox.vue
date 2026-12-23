<script setup lang="ts">
import { BookOpen, Building2, Download, FileJson, Filter } from 'lucide-vue-next'
import { useRoute } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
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
import Label from '~/components/ui/Label.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { downloadCsv } from '~/lib/csv-export'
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

const route = useRoute()
const id = computed(() => String(route.params.id || ''))
const { permissions } = usePortalAuth()
const permitted = computed(() => permissions.value.includes('organisations.manage'))
const { request, online, refresh } = useScopedRpc(() => permitted.value && !id.value)
const term = ref('')
const status = ref('')
const filter = shallowRef({ term: '', status: '', pages: [null] as Cursor[] })
const page = computed(() => filter.value.pages.length)
const selectedIds = shallowRef<string[]>([])
const directory = shallowRef<EnquiryContext>()
const bulkMode = ref<'assign' | 'status' | null>(null)
const bulkAssignee = ref('')
const bulkStatus = ref('')
const bulkReason = ref('')
const bulkBusy = ref(false)
const bulkNotice = ref('')
const bulkError = ref('')

watch(
  request,
  () => {
    term.value = status.value = ''
    filter.value = { term: '', status: '', pages: [null] }
    selectedIds.value = []
    directory.value = undefined
    bulkMode.value = null
    bulkNotice.value = bulkError.value = ''
  },
  { flush: 'sync' },
)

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
)

watch(inbox, () => {
  selectedIds.value = []
})

function search() {
  const next = { term: term.value.trim(), status: status.value, pages: [null] }
  if (JSON.stringify(next) === JSON.stringify(filter.value)) reload()
  else filter.value = next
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
  selectedIds.value = inbox.value?.items.map((row) => row.id) ?? []
}

function clearSelection() {
  selectedIds.value = []
}

function exportEnquiriesCsv() {
  const items = inbox.value?.items ?? []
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

const commonNextStatuses = computed(() => {
  const items = inbox.value?.items ?? []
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
  const items = inbox.value?.items ?? []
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
  <AsyncState v-if="!permitted || (id && !z.uuid().safeParse(id).success)" state="denied" />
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
          :disabled="!inbox?.items.length"
          @click="exportEnquiriesCsv"
        >
          <Download class="size-4" aria-hidden="true" />
          CSV exportieren
        </Button>
        <Button variant="outline" size="sm" shape="pill" as-child>
          <RouterLink to="/courses">
            <BookOpen class="size-4" aria-hidden="true" />
            Kurse
          </RouterLink>
        </Button>
        <Button variant="outline" size="sm" shape="pill" as-child>
          <RouterLink to="/companies">
            <Building2 class="size-4" aria-hidden="true" />
            Unternehmen / Self-Service
          </RouterLink>
        </Button>
        <Button variant="outline" size="sm" shape="pill" as-child>
          <RouterLink to="/courses/exchange">
            <FileJson class="size-4" aria-hidden="true" />
            Kursimport &amp; Export
          </RouterLink>
        </Button>
      </template>
    </PageHeader>
    <Card accent="blue" class="rounded-2xl">
      <form
        role="search"
        class="grid items-end gap-3 md:grid-cols-[minmax(0,1fr)_minmax(12rem,16rem)_auto]"
        @submit.prevent="search"
      >
        <FieldLabel label="Unternehmen oder Thema">
          <SearchField v-model="term" label="Unternehmen oder Thema" maxlength="200" autocomplete="off" />
        </FieldLabel>
        <FieldLabel label="Status">
          <Select v-model="status">
            <option value="">Alle Anfragen</option>
            <option v-for="(label, key) in statuses" :key="key" :value="key">{{ label }}</option>
          </Select>
        </FieldLabel>
        <Button type="submit" shape="pill" :disabled="!request"><Filter aria-hidden="true" />Filtern</Button>
      </form>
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
        v-if="inbox.items.length"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
        role="region"
        aria-label="Sammelaktionen für Anfragen"
      >
        <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
        <Button
          size="sm"
          variant="outline"
          shape="pill"
          :disabled="bulkBusy || selectedIds.length === inbox.items.length"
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
        </template>
      </div>
      <Card
        v-if="inbox.items.length"
        accent="lilac"
        class="divide-y divide-hairline/80 overflow-hidden rounded-2xl p-0"
      >
        <div
          v-for="row in inbox.items"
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
        </div>
      </Card>
      <AsyncState v-else state="empty" message="Keine passenden Anfragen." />
      <CasePagination :page="page" :more="!!inbox.next" @previous="turn(false)" @next="turn(true)" />
    </template>
    <Dialog
      v-if="bulkMode"
      :open="!!bulkMode"
      :title="bulkMode === 'assign' ? 'Zuständigkeit für Auswahl setzen' : 'Status für Auswahl ändern'"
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
            v-if="bulkMode === 'assign' || commonNextStatuses.length"
            type="submit"
            shape="pill"
            :disabled="bulkBusy || (bulkMode === 'status' && (!bulkStatus || !bulkReason.trim()))"
          >
            {{ bulkBusy ? 'Wird gespeichert …' : 'Übernehmen' }}
          </Button>
        </div>
      </form>
    </Dialog>
  </div>
</template>
