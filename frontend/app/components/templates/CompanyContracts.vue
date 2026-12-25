<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ContractUpload from '~/components/molecules/ContractUpload.vue'
import {
  companyContracts,
  reviewContract,
  managerContracts,
  type ContractCompany,
  type CompanyContract,
} from '~/lib/company-contracts'
import type { CompanyContext } from '~/lib/company-directory'
import { downloadCsv } from '~/lib/csv-export'
import { downloadContract, saveBlob } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { formatDateDe } from '~/lib/format-cache'
import { abortSignalAny } from '~/lib/abort-signal'
import { invalidateDomainQueries } from '~/lib/query-client'
const props = defineProps<{
  ctx: CompanyContext
  company: ContractCompany
  management?: boolean
  autoOpen?: boolean
}>()
const config = useRuntimeConfig().public
let controller = new AbortController()
let ctx: CompanyContext = { ...props.ctx, signal: abortSignalAny([controller.signal, props.ctx.signal]) }
watch(
  () => props.ctx,
  (nextCtx) => {
    controller.abort()
    controller = new AbortController()
    ctx = { ...nextCtx, signal: abortSignalAny([controller.signal, nextCtx.signal]) }
  },
)
onScopeDispose(() => controller.abort())
const open = ref(false)
const loaded = ref(false)
const rows = shallowRef<CompanyContract[]>([])
const more = ref(false)
const review = ref(false)
const busy = ref(false)
const error = ref('')
const notice = ref('')
const revision = ref(0)
const editing = shallowRef<CompanyContract>()
const expiry = ref('')
const search = ref('')
const statusFilter = ref<'all' | 'active' | 'expired' | 'pending'>('all')
const selectedIds = shallowRef<string[]>([])
const lastSelectedId = ref('')
const bulkDialog = ref<'approve' | 'revoke' | null>(null)
const bulkExpiry = ref('')

const statusItems = computed<ToggleGroupChoice[]>(() => {
  const all = rows.value
  return [
    { value: 'all', label: `Alle (${all.length})` },
    { value: 'active', label: `Aktiv (${all.filter((r) => r.active).length})` },
    { value: 'expired', label: `Abgelaufen (${all.filter((r) => !r.active && r.approved).length})` },
    {
      value: 'pending',
      label: `Nicht freigegeben (${all.filter((r) => !r.active && !r.approved).length})`,
    },
  ]
})

const filteredRows = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return rows.value.filter((row) => {
    if (statusFilter.value === 'active' && !row.active) return false
    if (statusFilter.value === 'expired' && (row.active || !row.approved)) return false
    if (statusFilter.value === 'pending' && (row.active || row.approved)) return false
    if (!term) return true
    return [row.file_name, row.valid_until ?? ''].some((val) => val.toLocaleLowerCase('de').includes(term))
  })
})

const hasActiveFilters = computed(() => Boolean(search.value.trim()) || statusFilter.value !== 'all')

function resetFilters() {
  search.value = ''
  statusFilter.value = 'all'
  lastSelectedId.value = ''
}

watch([search, statusFilter], () => {
  const allowed = new Set(filteredRows.value.map((row) => row.id))
  const pruned = selectedIds.value.filter((id) => allowed.has(id))
  if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
})

function onStatusFilterChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'expired' || value === 'pending') {
    statusFilter.value = value
  }
}

let lastClickShift = false
function onCheckboxPointer(event: MouseEvent) {
  lastClickShift = event.shiftKey
}

function toggleSelect(id: string, checked: boolean) {
  if (lastClickShift && lastSelectedId.value && lastSelectedId.value !== id) {
    lastClickShift = false
    const ids = filteredRows.value.map((row) => row.id)
    const from = ids.indexOf(lastSelectedId.value)
    const to = ids.indexOf(id)
    if (from >= 0 && to >= 0) {
      const [start, end] = from < to ? [from, to] : [to, from]
      const range = ids.slice(start, end + 1)
      const next = new Set(selectedIds.value)
      for (const item of range) {
        if (checked) next.add(item)
        else next.delete(item)
      }
      selectedIds.value = [...next]
      lastSelectedId.value = id
      return
    }
  }
  lastClickShift = false
  lastSelectedId.value = id
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== id)
  }
}

function selectAllVisible() {
  selectedIds.value = filteredRows.value.map((row) => row.id)
}

function clearSelection() {
  selectedIds.value = []
  lastSelectedId.value = ''
}

function openBulkDialog(mode: 'approve' | 'revoke') {
  bulkExpiry.value = ''
  bulkDialog.value = mode
}

function runBulkDecision() {
  const mode = bulkDialog.value
  bulkDialog.value = null
  if (!mode || !review.value || !selectedIds.value.length) return
  const approved = mode === 'approve'
  const idSet = new Set(selectedIds.value)
  const selectedRows = filteredRows.value.filter((row) => idSet.has(row.id))
  if (!selectedRows.length) return
  const until = approved ? bulkExpiry.value : ''
  const eligible = selectedRows.filter((row) =>
    approved ? !row.approved || (row.valid_until ?? '') !== until : row.approved,
  )
  const skipped = selectedRows.length - eligible.length
  if (!eligible.length) {
    notice.value = approved
      ? `${skipped} Vertrag/Verträge waren bereits entsprechend freigegeben.`
      : `${skipped} Vertrag/Verträge waren bereits nicht freigegeben.`
    return
  }
  void run(async () => {
    let ok = 0
    let failedCount = 0
    for (const item of eligible) {
      if (ctx.signal.aborted) return
      try {
        await reviewContract(ctx, props.company, item, approved, until)
        ok++
      } catch {
        failedCount++
      }
    }
    selectedIds.value = []
    if (ok > 0) invalidateDomainQueries('contracts:', 'companies:')
    await load(true)
    if (failedCount) {
      error.value = `${failedCount} Vertrag/Verträge konnten nicht aktualisiert werden.`
    }
    if (ok) {
      const base = approved ? `${ok} Vertrag/Verträge freigegeben` : `${ok} Freigabe(n) aufgehoben`
      notice.value = skipped ? `${base}, ${skipped} übersprungen.` : `${base}.`
    } else if (skipped) {
      notice.value = `${skipped} Vertrag/Verträge übersprungen.`
    }
  })
}

function formatDate(value: string) {
  const iso = /^\d{4}-\d{2}-\d{2}$/.test(value) ? value + 'T00:00:00Z' : value
  const time = Date.parse(iso)
  if (!Number.isFinite(time)) return value
  return formatDateDe(time, 'UTC')
}
async function load(reset = false) {
  if (reset) {
    rows.value = []
    loaded.value = false
    more.value = false
    review.value = !!props.management && managerContracts(ctx)
    editing.value = undefined
    selectedIds.value = []
  }
  const page = await companyContracts(ctx, props.company.id, rows.value.at(-1))
  if (ctx.signal.aborted) return
  rows.value = [...rows.value, ...page.items]
  more.value = page.has_more
  review.value = review.value && page.can_review
  loaded.value = true
}
async function run(action: () => Promise<void>) {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  error.value = notice.value = ''
  try {
    await action()
  } catch (cause) {
    if (!ctx.signal.aborted)
      error.value =
        cause instanceof Error && cause.message === 'changed'
          ? 'Vertrag wurde geändert. Bitte öffne ihn erneut.'
          : 'Anfrage nicht bestätigt. Bitte prüfe den aktuellen Stand.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
function toggle() {
  open.value = !open.value
  if (open.value) void run(() => load(true))
  else {
    rows.value = []
    selectedIds.value = []
  }
}
function upload(file: File, request: string) {
  if (props.company.archived_at || !loaded.value || (props.management && !managerContracts(ctx))) return
  void run(async () => {
    try {
      await uploadDocument(
        ctx.client,
        ctx.session,
        config,
        { scope: 'organisation', kind: 'organisation_contract', organisationId: props.company.id },
        file,
        request,
        ctx.signal,
      )
    } catch (cause) {
      error.value = uploadFailure(cause)
      return
    }
    revision.value++
    invalidateDomainQueries('contracts:', 'companies:')
    await load(true)
    notice.value = 'Vertragsdatei gespeichert.'
  })
}
function edit(row: CompanyContract) {
  editing.value = row
  expiry.value = row.valid_until ?? ''
}
function decide(approved: boolean) {
  const item = editing.value
  if (!item || !review.value) return
  void run(async () => {
    await reviewContract(ctx, props.company, item, approved, expiry.value)
    invalidateDomainQueries('contracts:', 'companies:')
    await load(true)
    notice.value = approved ? 'Vertrag freigegeben.' : 'Freigabe aufgehoben.'
  })
}
function download(row: CompanyContract) {
  void run(() =>
    downloadContract({
      ...ctx,
      config,
      organisationId: props.company.id,
      documentId: row.id,
      name: row.file_name,
    }),
  )
}
function exportContractsCsv() {
  const idSet = new Set(selectedIds.value)
  const targets = selectedIds.value.length
    ? filteredRows.value.filter((row) => idSet.has(row.id))
    : filteredRows.value
  if (!targets.length) return
  downloadCsv(
    `rahmenvertraege-${
      props.company.name
        .toLocaleLowerCase('de')
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '') || 'unternehmen'
    }.csv`,
    ['Datei', 'Status', 'Freigegeben', 'Gültig bis'],
    targets.map((row) => [
      row.file_name,
      row.active ? 'Aktiv' : row.approved ? 'Abgelaufen' : 'Nicht freigegeben',
      row.approved ? 'Ja' : 'Nein',
      row.valid_until ? formatDate(row.valid_until) : '',
    ]),
  )
}
function exportContractsJson() {
  const idSet = new Set(selectedIds.value)
  const targets = selectedIds.value.length
    ? filteredRows.value.filter((row) => idSet.has(row.id))
    : filteredRows.value
  if (!targets.length) return
  saveBlob(
    new Blob(
      [
        JSON.stringify(
          {
            company_id: props.company.id,
            company_name: props.company.name,
            exported_at: new Date().toISOString(),
            count: targets.length,
            contracts: targets,
          },
          null,
          2,
        ),
      ],
      { type: 'application/json' },
    ),
    `rahmenvertraege-${
      props.company.name
        .toLocaleLowerCase('de')
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '') || 'unternehmen'
    }.json`,
  )
}
onMounted(() => {
  if (props.autoOpen && !open.value) {
    open.value = true
    void run(() => load(true))
  }
})
</script>
<template>
  <section class="grid min-w-0 gap-3 text-sm">
    <div v-if="!autoOpen" class="flex flex-wrap items-center gap-2">
      <UButton
        class="justify-self-start rounded-full whitespace-normal wrap-anywhere"
        color="neutral"
        variant="outline"
        :disabled="busy"
        :aria-expanded="open"
        @click="toggle"
        >{{ management ? 'Rahmenverträge' : company.name }}</UButton
      >
      <UButton
        v-if="open && filteredRows.length"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy"
        @click="exportContractsCsv"
      >
        CSV exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
      </UButton>
      <UButton
        v-if="open && filteredRows.length"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy"
        @click="exportContractsJson"
      >
        JSON exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
      </UButton>
    </div>
    <div v-else class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-semibold">{{ management ? 'Rahmenverträge' : company.name }}</h3>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="open && filteredRows.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="exportContractsCsv"
        >
          CSV exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
        </UButton>
        <UButton
          v-if="open && filteredRows.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="exportContractsJson"
        >
          JSON exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="run(() => load(true))"
        >
          Liste aktualisieren
        </UButton>
      </div>
    </div>
    <template v-if="open">
      <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
      <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
      <AsyncState v-if="busy && !loaded" state="loading" />
      <template v-if="loaded">
        <ContractUpload v-if="!company.archived_at" :key="revision" :busy="busy" @upload="upload" />
        <div v-if="rows.length" class="flex flex-wrap items-center gap-2">
          <SearchField
            v-model="search"
            class="w-full sm:min-w-48 sm:flex-1"
            label="Verträge durchsuchen"
            placeholder="Dateiname oder Ablaufdatum"
          />
          <PortalToggleGroup
            :model-value="statusFilter"
            :items="statusItems"
            label="Vertragsstatus filtern"
            :disabled="busy"
            @update:model-value="onStatusFilterChange"
          />
          <UButton
            v-if="hasActiveFilters"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="busy"
            @click="resetFilters"
          >
            Filter zurücksetzen
          </UButton>
        </div>
        <div
          v-if="review && !company.archived_at && filteredRows.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
        >
          <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || selectedIds.length === filteredRows.length"
            @click="selectAllVisible"
          >
            Alle auswählen
          </UButton>
          <UButton
            v-if="selectedIds.length"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="busy"
            @click="clearSelection"
          >
            Auswahl aufheben
          </UButton>
          <template v-if="selectedIds.length">
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="openBulkDialog('approve')"
            >
              Freigeben
            </UButton>
            <UButton
              size="sm"
              color="error"
              variant="solid"
              class="rounded-full"
              :disabled="busy"
              @click="openBulkDialog('revoke')"
            >
              Freigabe aufheben
            </UButton>
          </template>
        </div>
        <AsyncState v-if="!rows.length" state="empty" message="Keine Vertragsdateien hinterlegt." />
        <AsyncState
          v-else-if="!filteredRows.length"
          state="empty"
          message="Keine Verträge für diesen Filter gefunden."
        />
        <article
          v-for="row in filteredRows"
          :key="row.id"
          class="list-row-virtual grid min-w-0 gap-2 border-t border-hairline pt-3"
        >
          <div class="flex flex-wrap items-center gap-2">
            <UCheckbox
              v-if="review && !company.archived_at"
              :model-value="selectedIds.includes(row.id)"
              :disabled="busy"
              :aria-label="'Vertrag auswählen: ' + row.file_name"
              class="shrink-0"
              @click.capture="onCheckboxPointer"
              @update:model-value="toggleSelect(row.id, $event === true)"
            />
            <UButton
              class="justify-self-start rounded-full whitespace-normal wrap-anywhere"
              color="neutral"
              variant="outline"
              size="sm"
              :disabled="busy"
              @click="download(row)"
              >{{ row.file_name }}</UButton
            >
            <UBadge :color="row.active ? 'success' : row.approved ? 'warning' : 'neutral'" variant="subtle">
              {{ row.active ? 'Aktiv' : row.approved ? 'Abgelaufen' : 'Nicht freigegeben' }}
            </UBadge>
            <span v-if="row.valid_until" class="text-xs text-muted">
              Gültig bis {{ formatDate(row.valid_until) }}
            </span>
          </div>
          <template v-if="review && !company.archived_at">
            <UButton
              v-if="editing?.id !== row.id"
              color="neutral"
              variant="ghost"
              size="sm"
              class="justify-self-start rounded-full"
              :disabled="busy"
              @click="edit(row)"
              >Freigabe bearbeiten</UButton
            >
            <div v-else class="grid gap-2">
              <label class="grid gap-1 text-sm">
                <span class="font-medium">Gültig bis (optional)</span>
                <UInput v-model="expiry" type="date" :disabled="busy" class="w-full" />
              </label>
              <div class="flex flex-wrap gap-2">
                <UButton
                  size="sm"
                  color="primary"
                  variant="solid"
                  class="rounded-full"
                  :disabled="busy"
                  @click="decide(true)"
                  >Freigabe speichern</UButton
                >
                <UButton
                  v-if="row.approved"
                  size="sm"
                  color="error"
                  variant="solid"
                  class="rounded-full"
                  :disabled="busy"
                  @click="decide(false)"
                  >Freigabe aufheben</UButton
                >
                <UButton
                  size="sm"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="busy"
                  @click="editing = undefined"
                >
                  Abbrechen
                </UButton>
              </div>
            </div>
          </template>
        </article>
        <InfiniteSentinel v-if="more && !busy && !error" @visible="run(() => load())" />
      </template>
    </template>
    <UModal
      :open="!!bulkDialog"
      :dismissible="!busy"
      :title="bulkDialog === 'approve' ? 'Ausgewählte Verträge freigeben' : 'Freigaben für Auswahl aufheben'"
      :description="`${selectedIds.length} ausgewählte Verträge für ${company.name}.`"
      :ui="{
        content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
        header: 'surface-hero tone-blue',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
        footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
      }"
      @update:open="!$event && !busy && (bulkDialog = null)"
    >
      <template #body>
        <div class="grid gap-3 text-sm">
          <label v-if="bulkDialog === 'approve'" class="grid gap-1">
            <span class="font-medium">Gemeinsames Ablaufdatum (optional)</span>
            <UInput v-model="bulkExpiry" type="date" :disabled="busy" class="w-full" />
          </label>
          <p v-else class="text-muted">Die Freigabe der ausgewählten Verträge wird aufgehoben.</p>
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="bulkDialog = null"
          >
            Abbrechen
          </UButton>
          <UButton
            :color="bulkDialog === 'approve' ? 'primary' : 'error'"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="runBulkDecision"
          >
            {{ bulkDialog === 'approve' ? 'Freigeben bestätigen' : 'Aufheben bestätigen' }}
          </UButton>
        </div>
      </template>
    </UModal>
  </section>
</template>
