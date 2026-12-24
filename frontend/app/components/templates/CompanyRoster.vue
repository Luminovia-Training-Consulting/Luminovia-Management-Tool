<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import {
  isBlockConflict,
  readRoster,
  changeRoster,
  restrictions,
  setRestriction,
  type Roster,
  type Restrictions,
  type CompanyLecturerBlock,
} from '~/lib/company-roster'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
const props = withDefaults(
  defineProps<{
    ctx: CompanyContext
    company: ActiveCompany
    autoLoadBlocks?: boolean
    autoLoadRoster?: boolean
    embedded?: boolean
  }>(),
  { autoLoadBlocks: true, autoLoadRoster: true, embedded: false },
)
const ctrl = new AbortController()
onScopeDispose(() => ctrl.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
const roster = shallowRef<Roster>(),
  list = shallowRef<Restrictions>()
const selected = shallowRef<CompanyLecturerBlock>(),
  candidate = ref(''),
  selectedCandidateIds = shallowRef<string[]>([]),
  poolSearch = ref(''),
  selectedMemberIds = shallowRef<string[]>([]),
  confirmBulkRemovePool = ref(false),
  search = ref(''),
  applied = ref(''),
  statusFilter = ref<'all' | 'allowed' | 'blocked' | 'pool'>('all'),
  selectedIds = shallowRef<string[]>([]),
  confirmBulk = ref<'block' | 'unblock' | null>(null)
const pending = ref(''),
  busy = ref(false),
  notice = ref(''),
  noticeTone = ref<'info' | 'success' | 'destructive'>('info'),
  copiedKey = ref('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

async function copyLecturerId(key: string, id: string) {
  if (!id) return
  try {
    await navigator.clipboard.writeText(id)
    copiedKey.value = key
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 2000)
  } catch {
    copiedKey.value = ''
  }
}

const filteredMembers = computed(() => {
  const rows = roster.value?.members ?? []
  const term = poolSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return rows
  return rows.filter(
    (row) => row.display_name.toLocaleLowerCase('de').includes(term) || row.id.toLowerCase().includes(term),
  )
})
const filteredCandidates = computed(() => {
  const rows = roster.value?.candidates ?? []
  const term = poolSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return rows
  return rows.filter(
    (row) =>
      row.id === candidate.value ||
      row.display_name.toLocaleLowerCase('de').includes(term) ||
      row.id.toLowerCase().includes(term),
  )
})
watch(poolSearch, () => {
  const allowed = new Set(filteredMembers.value.map((row) => row.id))
  const pruned = selectedMemberIds.value.filter((id) => allowed.has(id))
  if (pruned.length !== selectedMemberIds.value.length) selectedMemberIds.value = pruned
  const allowedCand = new Set(filteredCandidates.value.map((row) => row.id))
  const prunedCand = selectedCandidateIds.value.filter((id) => allowedCand.has(id))
  if (prunedCand.length !== selectedCandidateIds.value.length) selectedCandidateIds.value = prunedCand
})
function toggleCandidateSelect(id: string, checked: boolean) {
  if (checked) {
    if (!selectedCandidateIds.value.includes(id))
      selectedCandidateIds.value = [...selectedCandidateIds.value, id]
  } else {
    selectedCandidateIds.value = selectedCandidateIds.value.filter((item) => item !== id)
  }
}
function toggleMemberSelect(id: string, checked: boolean) {
  if (checked) {
    if (!selectedMemberIds.value.includes(id)) selectedMemberIds.value = [...selectedMemberIds.value, id]
  } else {
    selectedMemberIds.value = selectedMemberIds.value.filter((item) => item !== id)
  }
}
function selectAllMembers() {
  selectedMemberIds.value = filteredMembers.value.map((row) => row.id)
}
function clearMemberSelection() {
  selectedMemberIds.value = []
}
function exportPoolCsv() {
  const idSet = new Set(selectedMemberIds.value)
  const targets = selectedMemberIds.value.length
    ? filteredMembers.value.filter((row) => idSet.has(row.id))
    : filteredMembers.value
  if (!targets.length) return
  downloadCsv(
    `luminovia-dozentenpool-${props.company.id.slice(0, 8)}.csv`,
    ['Unternehmen', 'Lehrkraft', 'Lehrkraft-ID'],
    targets.map((row) => [props.company.name, row.display_name, row.id]),
  )
}
function exportPoolJson() {
  const idSet = new Set(selectedMemberIds.value)
  const targets = selectedMemberIds.value.length
    ? filteredMembers.value.filter((row) => idSet.has(row.id))
    : filteredMembers.value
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
            members: targets,
          },
          null,
          2,
        ),
      ],
      { type: 'application/json' },
    ),
    `luminovia-dozentenpool-${props.company.id.slice(0, 8)}.json`,
  )
}
const memberIds = computed(() => new Set((roster.value?.members ?? []).map((row) => row.id)))
const blockedCount = computed(() => list.value?.rows.filter((row) => row.blocked).length ?? 0)
const allowedCount = computed(() => list.value?.rows.filter((row) => !row.blocked).length ?? 0)
const poolCount = computed(
  () => list.value?.rows.filter((row) => memberIds.value.has(row.lecturer_id)).length ?? 0,
)
const filterItems = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: list.value ? `Alle (${list.value.rows.length})` : 'Alle' },
  { value: 'allowed', label: `Freigegeben (${allowedCount.value})` },
  { value: 'blocked', label: `Gesperrt (${blockedCount.value})` },
  { value: 'pool', label: `Im Pool (${poolCount.value})` },
])
function onFilterChange(value: unknown) {
  if (value === 'all' || value === 'allowed' || value === 'blocked' || value === 'pool') {
    statusFilter.value = value
    selectedIds.value = []
  }
}
const clientFilterActive = computed(() => Boolean(list.value && !list.value.more && !applied.value.trim()))
const visibleRows = computed(() => {
  const rows = list.value?.rows ?? []
  const term = clientFilterActive.value ? search.value.trim().toLocaleLowerCase('de') : ''
  return rows.filter((row) => {
    if (statusFilter.value === 'allowed' && row.blocked) return false
    if (statusFilter.value === 'blocked' && !row.blocked) return false
    if (statusFilter.value === 'pool' && !memberIds.value.has(row.lecturer_id)) return false
    if (term && !row.display_name.toLocaleLowerCase('de').includes(term)) return false
    return true
  })
})
function exportBlocksCsv() {
  const idSet = new Set(selectedIds.value)
  const targets = selectedIds.value.length
    ? visibleRows.value.filter((row) => idSet.has(row.lecturer_id))
    : visibleRows.value
  if (!targets.length) return
  downloadCsv(
    `luminovia-dozentensperren-${props.company.id.slice(0, 8)}.csv`,
    ['Unternehmen', 'Lehrkraft', 'Status', 'Im Pool', 'Lehrkraft-ID'],
    targets.map((row) => [
      props.company.name,
      row.display_name,
      row.blocked ? 'Gesperrt' : 'Freigegeben',
      memberIds.value.has(row.lecturer_id) ? 'Ja' : 'Nein',
      row.lecturer_id,
    ]),
  )
}
function exportBlocksJson() {
  const idSet = new Set(selectedIds.value)
  const targets = selectedIds.value.length
    ? visibleRows.value.filter((row) => idSet.has(row.lecturer_id))
    : visibleRows.value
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
            blocks: targets.map((row) => ({ ...row, in_pool: memberIds.value.has(row.lecturer_id) })),
          },
          null,
          2,
        ),
      ],
      { type: 'application/json' },
    ),
    `luminovia-dozentensperren-${props.company.id.slice(0, 8)}.json`,
  )
}
function toggleSelect(lecturerId: string, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(lecturerId)) selectedIds.value = [...selectedIds.value, lecturerId]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== lecturerId)
  }
}
function selectAllVisible() {
  selectedIds.value = visibleRows.value.map((row) => row.lecturer_id)
}
function clearSelection() {
  selectedIds.value = []
}
async function request(action: () => Promise<void>, mutation = false, onConflict?: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  notice.value = ''
  try {
    await action()
    if (mutation && !ctx.signal.aborted) {
      notice.value = 'Änderung bestätigt.'
      noticeTone.value = 'success'
    }
  } catch (error) {
    if (onConflict && isBlockConflict(error) && !ctx.signal.aborted) {
      try {
        await onConflict()
        if (!ctx.signal.aborted) {
          notice.value = 'Der Status hat sich geändert. Der aktuelle Stand wurde neu geladen.'
          noticeTone.value = 'info'
        }
        return
      } catch {
        // Fall through to full reset if reload also fails.
      }
    }
    if (!ctx.signal.aborted) {
      notice.value = 'Keine Bestätigung. Der zuletzt geladene Stand bleibt sichtbar; bitte aktualisieren.'
      noticeTone.value = 'destructive'
    }
  } finally {
    busy.value = false
    pending.value = ''
    selected.value = undefined
    candidate.value = ''
  }
}
async function loadRoster() {
  roster.value = await readRoster(ctx, props.company)
  selectedMemberIds.value = []
  selectedCandidateIds.value = []
}
async function loadList(preserveApplied = false) {
  if (!preserveApplied) applied.value = search.value
  list.value = await restrictions(ctx, props.company, applied.value)
  selectedIds.value = []
}
async function reloadBoth() {
  const [rosterResult, blocksResult] = await Promise.allSettled([loadRoster(), loadList(true)])
  if (rosterResult.status === 'rejected' && blocksResult.status === 'rejected') {
    throw rosterResult.reason
  }
}
function assign(id: string, remove: boolean) {
  const previous = roster.value
  if (!previous) return
  void request(async () => {
    await changeRoster(ctx, props.company, previous, id, remove)
    await reloadBoth()
  }, true)
}
async function runBulkAddPool() {
  const previous = roster.value
  if (!previous || !previous.can_add || busy.value || !selectedCandidateIds.value.length) return
  const idSet = new Set(selectedCandidateIds.value)
  const targets = previous.candidates.filter((row) => idSet.has(row.id))
  if (!targets.length) return
  busy.value = true
  notice.value = ''
  let ok = 0
  let failed = 0
  try {
    for (const entry of targets) {
      if (ctx.signal.aborted) return
      try {
        await changeRoster(ctx, props.company, previous, entry.id, false)
        ok++
      } catch {
        failed++
      }
    }
    if (ctx.signal.aborted) return
    await reloadBoth()
    if (ok && !failed) {
      notice.value = `${ok} Lehrkraft/Lehrkräfte dem Pool zugeordnet.`
      noticeTone.value = 'success'
    } else if (ok && failed) {
      notice.value = `${ok} zugeordnet, ${failed} konnten nicht zugeordnet werden. Liste wurde aktualisiert.`
      noticeTone.value = 'info'
    } else {
      notice.value = `${failed} Zuordnung(en) konnten nicht bestätigt werden.`
      noticeTone.value = 'destructive'
    }
  } finally {
    if (!ctx.signal.aborted) {
      busy.value = false
      selectedCandidateIds.value = []
    }
  }
}
async function runBulkRemovePool() {
  confirmBulkRemovePool.value = false
  const previous = roster.value
  if (!previous || busy.value || !selectedMemberIds.value.length) return
  const idSet = new Set(selectedMemberIds.value)
  const targets = previous.members.filter((row) => idSet.has(row.id))
  if (!targets.length) return
  busy.value = true
  notice.value = ''
  let ok = 0
  let failed = 0
  try {
    for (const member of targets) {
      if (ctx.signal.aborted) return
      try {
        await changeRoster(ctx, props.company, previous, member.id, true)
        ok++
      } catch {
        failed++
      }
    }
    if (ctx.signal.aborted) return
    await reloadBoth()
    if (ok && !failed) {
      notice.value = `${ok} Lehrkraft/Lehrkräfte aus dem Pool entfernt.`
      noticeTone.value = 'success'
    } else if (ok && failed) {
      notice.value = `${ok} entfernt, ${failed} konnten nicht entfernt werden. Liste wurde aktualisiert.`
      noticeTone.value = 'info'
    } else {
      notice.value = `${failed} Zuordnung(en) konnten nicht aufgehoben werden.`
      noticeTone.value = 'destructive'
    }
  } finally {
    if (!ctx.signal.aborted) {
      busy.value = false
      selectedMemberIds.value = []
    }
  }
}
function toggle(entry: CompanyLecturerBlock) {
  const previous = list.value
  if (!previous) return
  void request(
    async () => {
      await setRestriction(ctx, props.company, previous, entry)
      await reloadBoth()
    },
    true,
    reloadBoth,
  )
}
async function runBulkRestriction() {
  const action = confirmBulk.value
  confirmBulk.value = null
  const previous = list.value
  if (!action || !previous || !previous.can_write || busy.value || !selectedIds.value.length) return
  const targetBlocked = action === 'block'
  const idSet = new Set(selectedIds.value)
  const targets = previous.rows.filter((row) => idSet.has(row.lecturer_id) && row.blocked !== targetBlocked)
  if (!targets.length) {
    notice.value = targetBlocked
      ? 'Keine freigegebenen Lehrkräfte ausgewählt.'
      : 'Keine gesperrten Lehrkräfte ausgewählt.'
    noticeTone.value = 'info'
    return
  }
  busy.value = true
  notice.value = ''
  let succeeded = 0
  let failed = 0
  try {
    for (const entry of targets) {
      if (ctx.signal.aborted) return
      try {
        await setRestriction(ctx, props.company, previous, entry)
        succeeded++
      } catch {
        failed++
      }
    }
    if (ctx.signal.aborted) return
    await reloadBoth()
    if (succeeded && !failed) {
      notice.value = targetBlocked
        ? `${succeeded} Lehrkraft/Lehrkräfte gesperrt.`
        : `${succeeded} Lehrkraft/Lehrkräfte freigegeben.`
      noticeTone.value = 'success'
    } else if (succeeded && failed) {
      notice.value = `${succeeded} geändert, ${failed} konnten nicht bestätigt werden. Liste wurde aktualisiert.`
      noticeTone.value = 'info'
    } else {
      notice.value = `${failed} Änderung(en) konnten nicht bestätigt werden. Bitte prüfe den aktuellen Stand.`
      noticeTone.value = 'destructive'
    }
  } finally {
    if (!ctx.signal.aborted) {
      busy.value = false
      selectedIds.value = []
      selected.value = undefined
    }
  }
}
let searchTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(searchTimer))
watch(search, (value) => {
  clearTimeout(searchTimer)
  const visibleSet = new Set(visibleRows.value.map((row) => row.lecturer_id))
  const pruned = selectedIds.value.filter((id) => visibleSet.has(id))
  if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
  if (!list.value || value === applied.value || clientFilterActive.value) return
  searchTimer = setTimeout(() => {
    if (busy.value) return
    void request(loadList)
  }, 350)
})
const candidateItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...filteredCandidates.value.map((row) => selectItem(row.display_name, row.id)),
])
onMounted(() => {
  if (props.autoLoadBlocks && props.autoLoadRoster) {
    void request(reloadBoth)
  } else if (props.autoLoadBlocks) {
    void request(loadList)
  } else if (props.autoLoadRoster) {
    void request(loadRoster)
  }
})
</script>
<template>
  <section class="grid min-w-0 gap-4 text-sm" :class="embedded ? '' : 'border-t border-hairline/80 pt-3'">
    <div class="grid min-w-0 gap-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display font-semibold">Lehrkräfte</h3>
        <div class="flex flex-wrap items-center gap-2">
          <UButton
            v-if="roster && filteredMembers.length"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="busy"
            @click="exportPoolCsv"
          >
            CSV exportieren
          </UButton>
          <UButton
            v-if="roster && filteredMembers.length"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="busy"
            @click="exportPoolJson"
          >
            JSON exportieren
          </UButton>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="request(loadRoster)"
            >{{ roster ? 'Liste aktualisieren' : 'Lehrkräfte anzeigen' }}</UButton
          >
        </div>
      </div>
      <template v-if="roster">
        <SearchField
          v-if="roster.members.length || roster.candidates.length"
          v-model="poolSearch"
          label="Pool und Kandidaten durchsuchen"
          placeholder="Name oder Lehrkraft-ID"
          :disabled="busy"
        />
        <div
          v-if="filteredMembers.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
          role="region"
          aria-label="Sammelaktionen für Dozentenpool"
        >
          <span class="font-medium tabular-nums">{{ selectedMemberIds.length }} ausgewählt</span>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || selectedMemberIds.length === filteredMembers.length"
            @click="selectAllMembers"
          >
            Alle auswählen
          </UButton>
          <UButton
            v-if="selectedMemberIds.length"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="busy"
            @click="clearMemberSelection"
          >
            Auswahl aufheben
          </UButton>
          <UButton
            v-if="selectedMemberIds.length"
            size="sm"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="confirmBulkRemovePool = true"
          >
            Auswahl entfernen ({{ selectedMemberIds.length }})
          </UButton>
        </div>
        <AsyncState v-if="!roster.members.length" state="empty" message="Keine zugeordneten Lehrkräfte." />
        <AsyncState
          v-else-if="!filteredMembers.length"
          state="empty"
          message="Keine passenden Lehrkräfte im Pool."
        />
        <ul v-else class="divide-y divide-hairline/80">
          <li
            v-for="row in filteredMembers"
            :key="row.id"
            class="list-row-virtual flex flex-wrap items-center justify-between gap-2 py-2.5 wrap-anywhere"
          >
            <div class="flex flex-wrap items-center gap-2">
              <UCheckbox
                :model-value="selectedMemberIds.includes(row.id)"
                :disabled="busy"
                :aria-label="'Pool-Lehrkraft auswählen: ' + row.display_name"
                @update:model-value="toggleMemberSelect(row.id, $event === true)"
              />
              <span class="font-medium">{{ row.display_name }}</span>
              <UBadge color="info" variant="subtle">Im Pool</UBadge>
              <UButton
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                :icon="copiedKey === 'pool:' + row.id ? 'i-lucide-check' : 'i-lucide-copy'"
                class="rounded-full"
                aria-label="Lehrkraft-ID kopieren"
                @click="copyLecturerId('pool:' + row.id, row.id)"
              />
            </div>
            <div v-if="pending === row.id" class="flex flex-wrap items-center gap-2">
              <span class="text-xs text-muted-foreground">Zuordnung zu {{ company.name }} aufheben?</span>
              <UButton
                size="sm"
                color="error"
                variant="solid"
                class="rounded-full"
                :disabled="busy"
                @click="assign(row.id, true)"
              >
                Entfernen bestätigen
              </UButton>
              <UButton
                size="sm"
                color="neutral"
                variant="ghost"
                class="rounded-full"
                :disabled="busy"
                @click="pending = ''"
                >Abbrechen</UButton
              >
            </div>
            <UButton
              v-else
              size="sm"
              color="neutral"
              variant="ghost"
              class="rounded-full"
              :disabled="busy"
              @click="pending = row.id"
            >
              Zuordnung aufheben
            </UButton>
          </li>
        </ul>
        <div v-if="roster.can_add && roster.candidates.length" class="grid gap-3">
          <div class="grid gap-2">
            <label class="grid gap-1 text-sm font-medium">
              <span>Lehrkraft auswählen</span>
              <USelect
                :model-value="toSelectValue(candidate)"
                :items="candidateItems"
                :disabled="busy"
                @update:model-value="candidate = fromSelectValue($event)"
              />
            </label>
            <UButton
              class="justify-self-start rounded-full"
              :disabled="busy || !candidate"
              @click="assign(candidate, false)"
            >
              Zuordnen
            </UButton>
          </div>
          <div
            v-if="filteredCandidates.length > 1"
            class="grid gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 p-3"
          >
            <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
              <span class="font-medium">Mehrere Lehrkräfte gleichzeitig zuordnen</span>
              <div class="flex flex-wrap items-center gap-2">
                <UButton
                  size="sm"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="busy || selectedCandidateIds.length === filteredCandidates.length"
                  @click="selectedCandidateIds = filteredCandidates.map((row) => row.id)"
                >
                  Alle markieren
                </UButton>
                <UButton
                  v-if="selectedCandidateIds.length"
                  size="sm"
                  color="neutral"
                  variant="ghost"
                  class="rounded-full"
                  :disabled="busy"
                  @click="selectedCandidateIds = []"
                >
                  Auswahl leeren
                </UButton>
              </div>
            </div>
            <ul class="grid max-h-48 gap-1.5 overflow-y-auto text-xs sm:grid-cols-2">
              <li v-for="row in filteredCandidates" :key="'cand-' + row.id">
                <UCheckbox
                  :model-value="selectedCandidateIds.includes(row.id)"
                  :disabled="busy"
                  :aria-label="'Kandidat auswählen: ' + row.display_name"
                  @update:model-value="toggleCandidateSelect(row.id, $event === true)"
                >
                  <template #label>
                    <span class="wrap-anywhere">{{ row.display_name }}</span>
                  </template>
                </UCheckbox>
              </li>
            </ul>
            <UButton
              size="sm"
              class="justify-self-start rounded-full"
              :disabled="busy || !selectedCandidateIds.length"
              @click="runBulkAddPool"
            >
              Auswahl zuordnen ({{ selectedCandidateIds.length }})
            </UButton>
          </div>
        </div>
      </template>
    </div>

    <div class="grid min-w-0 gap-3 border-t border-hairline/80 pt-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display font-semibold">Dozentensperren</h3>
        <div class="flex flex-wrap items-center gap-2">
          <UButton
            v-if="visibleRows.length"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="busy"
            @click="exportBlocksCsv"
          >
            CSV exportieren
          </UButton>
          <UButton
            v-if="visibleRows.length"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="busy"
            @click="exportBlocksJson"
          >
            JSON exportieren
          </UButton>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="request(loadList)"
            >{{ list ? 'Sperren aktualisieren' : 'Sperren laden' }}</UButton
          >
        </div>
      </div>
      <p class="text-muted-foreground">
        Sowohl durch das Unternehmen als auch durch die Verwaltung gesetzte Sperren werden hier angezeigt und
        können gesetzt oder aufgehoben werden. Eine Sperre entzieht den Zugriff auf Kurse dieses Unternehmens
        und verhindert neue Zuweisungen.
      </p>
      <template v-if="list">
        <form class="flex flex-wrap items-end gap-2" @submit.prevent="request(loadList)">
          <SearchField
            v-model="search"
            class="w-full sm:min-w-48 sm:flex-1"
            label="Lehrkraft suchen"
            maxlength="120"
            :disabled="busy"
          />
          <UButton type="submit" color="neutral" variant="outline" class="rounded-full" :disabled="busy"
            >Suchen</UButton
          >
        </form>
        <div class="flex flex-wrap items-center gap-2">
          <PortalToggleGroup
            :model-value="statusFilter"
            :items="filterItems"
            label="Lehrkräfte nach Status filtern"
            :disabled="busy"
            @update:model-value="onFilterChange"
          />
        </div>
        <div
          v-if="list.can_write && visibleRows.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
          role="region"
          aria-label="Sammelaktionen für Dozentensperren"
        >
          <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || selectedIds.length === visibleRows.length"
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
              @click="confirmBulk = 'unblock'"
            >
              Ausgewählte freigeben
            </UButton>
            <UButton
              size="sm"
              color="error"
              variant="solid"
              class="rounded-full"
              :disabled="busy"
              @click="confirmBulk = 'block'"
            >
              Ausgewählte sperren
            </UButton>
          </template>
        </div>
        <UAlert
          v-if="!list.can_write"
          color="info"
          variant="subtle"
          role="status"
          description="Sperren können derzeit nur eingesehen werden."
        />
        <AsyncState v-if="!list.rows.length" state="empty" message="Keine passenden Lehrkräfte." />
        <AsyncState
          v-else-if="!visibleRows.length"
          state="empty"
          message="Keine Lehrkräfte in dieser Filterauswahl."
        />
        <ul v-else class="divide-y divide-hairline/80">
          <li
            v-for="row in visibleRows"
            :key="row.lecturer_id"
            class="list-row-virtual grid gap-2 py-2.5 wrap-anywhere"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <UCheckbox
                  v-if="list.can_write"
                  :model-value="selectedIds.includes(row.lecturer_id)"
                  :disabled="busy"
                  :aria-label="row.display_name + ' auswählen'"
                  @update:model-value="toggleSelect(row.lecturer_id, $event === true)"
                />
                <strong>{{ row.display_name }}</strong>
                <UBadge :color="row.blocked ? 'error' : 'success'" variant="subtle">
                  {{ row.blocked ? 'Gesperrt' : 'Freigegeben' }}
                </UBadge>
                <UBadge v-if="memberIds.has(row.lecturer_id)" color="info" variant="subtle">Im Pool</UBadge>
                <UButton
                  type="button"
                  size="sm"
                  square
                  color="neutral"
                  variant="ghost"
                  :icon="copiedKey === 'blk:' + row.lecturer_id ? 'i-lucide-check' : 'i-lucide-copy'"
                  class="rounded-full"
                  aria-label="Lehrkraft-ID kopieren"
                  @click="copyLecturerId('blk:' + row.lecturer_id, row.lecturer_id)"
                />
              </div>
              <UButton
                v-if="list.can_write && selected !== row"
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="busy"
                @click="selected = row"
              >
                {{ row.blocked ? 'Freigeben' : 'Sperren' }}
              </UButton>
            </div>
            <div v-if="list.can_write && selected === row" class="grid gap-2">
              <p class="text-xs text-muted-foreground">
                {{
                  row.blocked
                    ? 'Der Zugriff wird bei bestehender Berechtigung wiederhergestellt.'
                    : 'Die Sperre entzieht den Zugriff auf Kurse dieses Unternehmens und verhindert neue Zuweisungen. Buchungen und Abrechnungen bleiben erhalten.'
                }}
              </p>
              <div class="flex flex-wrap gap-2">
                <UButton size="sm" class="rounded-full" :disabled="busy" @click="toggle(row)">
                  {{ row.blocked ? 'Freigabe' : 'Sperre' }} bestätigen
                </UButton>
                <UButton
                  size="sm"
                  color="neutral"
                  variant="ghost"
                  class="rounded-full"
                  :disabled="busy"
                  @click="selected = undefined"
                >
                  Abbrechen
                </UButton>
              </div>
            </div>
          </li>
        </ul>
        <p v-if="list.more" class="text-xs text-muted-foreground">
          Bitte die Suche für weitere Treffer eingrenzen.
        </p>
      </template>
    </div>
    <UAlert
      v-if="notice"
      :color="noticeTone === 'destructive' ? 'error' : noticeTone"
      variant="subtle"
      :role="noticeTone === 'destructive' ? 'alert' : 'status'"
      :description="notice"
    />
    <UModal
      v-if="confirmBulkRemovePool"
      :open="confirmBulkRemovePool"
      title="Ausgewählte Lehrkräfte aus Pool entfernen"
      :description="`${selectedMemberIds.length} ausgewählte Lehrkräfte aus ${company.name}.`"
      @update:open="!$event && !busy && (confirmBulkRemovePool = false)"
    >
      <template #body>
        <p class="text-sm text-muted-foreground">
          Die Pool-Zuordnung der ausgewählten Lehrkräfte für {{ company.name }} wird aufgehoben.
        </p>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="confirmBulkRemovePool = false"
          >
            Abbrechen
          </UButton>
          <UButton
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="runBulkRemovePool"
          >
            Entfernen bestätigen
          </UButton>
        </div>
      </template>
    </UModal>
    <UModal
      v-if="confirmBulk"
      :open="!!confirmBulk"
      :title="confirmBulk === 'block' ? 'Ausgewählte Lehrkräfte sperren' : 'Ausgewählte Lehrkräfte freigeben'"
      :description="`${selectedIds.length} ausgewählte Lehrkräfte für ${company.name}.`"
      @update:open="!$event && !busy && (confirmBulk = null)"
    >
      <template #body>
        <p class="text-sm text-muted-foreground">
          {{
            confirmBulk === 'block'
              ? 'Gesperrte Lehrkräfte verlieren den Zugriff auf Kurse dieses Unternehmens und können nicht neu zugewiesen werden.'
              : 'Die ausgewählten gesperrten Lehrkräfte werden für dieses Unternehmen wieder freigegeben.'
          }}
        </p>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="confirmBulk = null"
          >
            Abbrechen
          </UButton>
          <UButton
            :color="confirmBulk === 'block' ? 'error' : 'primary'"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="runBulkRestriction"
          >
            {{ confirmBulk === 'block' ? 'Sperren bestätigen' : 'Freigeben bestätigen' }}
          </UButton>
        </div>
      </template>
    </UModal>
  </section>
</template>
