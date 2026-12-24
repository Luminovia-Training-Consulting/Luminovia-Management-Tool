<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { Download, LoaderCircle, Search, UserCheck } from 'lucide-vue-next'
import type { CourseJsonExistingMatch } from '../../../shared/courses/course-json-batch-existing'
import type { ExchangeLecturerCandidate } from '~/lib/course-exchange'
import { validClassroomUrl } from '~/lib/course-workspace'
import { downloadCsv } from '~/lib/csv-export'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import type {
  Destination,
  ExchangeAction,
  ExchangeAssignee,
  ExchangeAudience,
  ExchangeMeetingDraft,
  ReviewRow,
  RowState,
} from '~/lib/exchange-review'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import ExchangeEntry from '~/components/organisms/ExchangeEntry.vue'
import ExchangeCommitCard from '~/components/molecules/ExchangeCommitCard.vue'

const props = defineProps<{
  rows: ReviewRow[]
  outcomes: Record<string, RowState>
  staff: boolean
  canManageOffers: boolean
  companyOptions: Destination[]
  companyOverrides: Record<string, string>
  globalCompanyName: string | null
  enabledKeys: Set<string>
  matches: Record<string, CourseJsonExistingMatch[]> | null
  locked: boolean
  actions: Record<string, string>
  copies: Record<string, boolean>
  lecturers: ExchangeLecturerCandidate[]
  lecturersByCompany?: Record<string, ExchangeLecturerCandidate[]>
  lecturersBusy: boolean
  lecturersLoaded: boolean
  lecturersIssue?: ExchangeDiagnostic
  bulkAssignee: ExchangeAssignee | null
  bulkFeedback: string
  showCommit: boolean
  committing: boolean
  commitCount: number
  complete?: number
  busy: boolean
  hasPlan: boolean
}>()

const approved = defineModel<boolean>('approved', { required: true })
const bulkAction = defineModel<ExchangeAction>('bulkAction', { required: true })
const bulkAudience = defineModel<ExchangeAudience>('bulkAudience', { required: true })
const bulkRequiresContract = defineModel<boolean>('bulkRequiresContract', { required: true })
const lecturerSearch = defineModel<string>('lecturerSearch', { required: true })
const lecturerRosterOnly = defineModel<boolean>('lecturerRosterOnly', { required: true })

const emit = defineEmits<{
  updateAction: [key: string, value: string]
  updateCopy: [key: string, value: boolean]
  updateCompany: [key: string, value: string]
  updateAssignee: [key: string, value: ExchangeAssignee | null]
  updateAudience: [key: string, value: ExchangeAudience]
  updateRequiresContract: [key: string, value: boolean]
  updateMeetingLink: [key: string, value: ExchangeMeetingDraft]
  updateBulkAssignee: [value: ExchangeAssignee | null]
  applyBulkAssignee: [targetKeys?: ReadonlySet<string>]
  applyBulkAssigneeAndAssign: [targetKeys?: ReadonlySet<string>]
  applyBulkMeetingLink: [draft: ExchangeMeetingDraft, targetKeys?: ReadonlySet<string>]
  applyBulkAction: [targetKeys?: ReadonlySet<string>]
  applyCopyDuplicates: [copyFlag: boolean, targetKeys?: ReadonlySet<string>]
  applyBulkAudience: [audience: ExchangeAudience, requiresContract: boolean, targetKeys?: ReadonlySet<string>]
  searchLecturers: []
  preview: [key: string]
  apply: []
  reset: []
}>()

const reviewSearch = ref('')
const statusFilter = ref<'all' | 'ready' | 'attention' | 'skip' | 'imported' | 'failed'>('all')
const selectedKeys = shallowRef<string[]>([])
const localFeedback = ref('')
const bulkOpen = ref(false)
const bulkMeetingUrl = ref('')
const bulkCompanyPlatform = ref(false)

const statusFilterLabels: Record<Exclude<typeof statusFilter.value, 'all'>, string> = {
  ready: 'Status: Bereit',
  attention: 'Status: Hinweise / Konflikte',
  skip: 'Status: Übersprungen',
  imported: 'Status: Importiert',
  failed: 'Status: Fehlgeschlagen',
}

const activeFilterChips = computed<ActiveFilterChip[]>(() => {
  const chips: ActiveFilterChip[] = []
  const term = reviewSearch.value.trim()
  if (term) chips.push({ key: 'search', label: `Suche: ${term}` })
  if (statusFilter.value !== 'all') {
    chips.push({ key: 'status', label: statusFilterLabels[statusFilter.value] })
  }
  return chips
})

function removeFilterChip(key: string) {
  if (key === 'search') reviewSearch.value = ''
  else if (key === 'status') statusFilter.value = 'all'
}

watch(
  () => props.rows,
  (nextRows) => {
    const valid = new Set(
      nextRows.filter((row) => props.outcomes[row.key]?.status !== 'imported').map((row) => row.key),
    )
    const pruned = selectedKeys.value.filter((key) => valid.has(key))
    if (pruned.length !== selectedKeys.value.length) selectedKeys.value = pruned
  },
)

const selectedSet = computed(() => new Set(selectedKeys.value))

const kpis = computed(() => {
  let ready = 0
  let skipped = 0
  let imported = 0
  let failed = 0
  for (const row of props.rows) {
    const outcome = props.outcomes[row.key]?.status
    if (outcome === 'imported') imported++
    else if (outcome === 'failed') failed++
    if (props.enabledKeys.has(row.key)) ready++
    if ((props.actions[row.key] ?? 'skip') === 'skip') skipped++
  }
  return { total: props.rows.length, ready, skipped, imported, failed }
})

const filteredRows = computed(() => {
  const term = reviewSearch.value.trim().toLocaleLowerCase('de')
  return props.rows.filter((row) => {
    const outcome = props.outcomes[row.key]?.status
    const action = props.actions[row.key] ?? 'skip'
    const isEnabled = props.enabledKeys.has(row.key)
    const hasAttention = !isEnabled || row.matches.length > 0 || row.parallel || row.companyMismatch
    if (statusFilter.value === 'ready' && !isEnabled) return false
    if (statusFilter.value === 'attention' && !hasAttention) return false
    if (statusFilter.value === 'skip' && action !== 'skip') return false
    if (statusFilter.value === 'imported' && outcome !== 'imported') return false
    if (statusFilter.value === 'failed' && outcome !== 'failed') return false
    if (!term) return true
    return [
      row.title,
      row.name,
      row.companyName ?? row.sourceCompany ?? '',
      row.effectiveAssigneeName ?? row.person ?? '',
      row.key,
    ].some((text) => text.toLocaleLowerCase('de').includes(term))
  })
})

const hasEnabledRows = computed(() =>
  props.rows.some((row) => props.enabledKeys.has(row.key) && props.outcomes[row.key]?.status !== 'imported'),
)
const hasAssignableRows = computed(() =>
  props.rows.some(
    (row) =>
      props.enabledKeys.has(row.key) && props.outcomes[row.key]?.status !== 'imported' && row.canAssign,
  ),
)
const hasAudienceEditableRows = computed(() =>
  props.rows.some(
    (row) =>
      props.enabledKeys.has(row.key) &&
      props.outcomes[row.key]?.status !== 'imported' &&
      row.canChangeAudience,
  ),
)
const duplicateCount = computed(
  () =>
    props.rows.filter(
      (row) =>
        props.enabledKeys.has(row.key) &&
        props.outcomes[row.key]?.status !== 'imported' &&
        (row.matches.length > 0 || Boolean(row.parallel)) &&
        (!selectedKeys.value.length || selectedSet.value.has(row.key)),
    ).length,
)
const bulkLecturerOptions = computed(() => {
  const chosen = props.bulkAssignee
  if (!chosen || props.lecturers.some((person) => person.id === chosen.id)) return props.lecturers
  return [{ id: chosen.id, display_name: chosen.display_name }, ...props.lecturers]
})
const activeFeedback = computed(() => localFeedback.value || props.bulkFeedback)

function lecturersForRow(row: ReviewRow): ExchangeLecturerCandidate[] {
  if (lecturerRosterOnly.value && row.companyId && props.lecturersByCompany?.[row.companyId]) {
    return props.lecturersByCompany[row.companyId]!
  }
  return props.lecturers
}

function toggleRowSelection(key: string, checked: boolean) {
  selectedKeys.value = checked
    ? selectedKeys.value.includes(key)
      ? selectedKeys.value
      : [...selectedKeys.value, key]
    : selectedKeys.value.filter((item) => item !== key)
  localFeedback.value = ''
}

function selectAllVisible() {
  selectedKeys.value = filteredRows.value
    .filter((row) => props.enabledKeys.has(row.key) && props.outcomes[row.key]?.status !== 'imported')
    .map((row) => row.key)
  localFeedback.value = ''
}

function clearSelection() {
  selectedKeys.value = []
  localFeedback.value = ''
}

function resetReviewFilters() {
  reviewSearch.value = ''
  statusFilter.value = 'all'
}

function exportReviewCsv() {
  const list = selectedKeys.value.length
    ? filteredRows.value.filter((row) => selectedSet.value.has(row.key))
    : filteredRows.value
  if (!list.length) return
  downloadCsv(
    selectedKeys.value.length ? 'luminovia-import-pruefung-auswahl.csv' : 'luminovia-import-pruefung.csv',
    [
      'Titel',
      'Datei',
      'Unternehmen',
      'Kanal',
      'Dozent',
      'Aktion',
      'Bereit',
      'Hinweise',
      'Ergebnis',
      'Diagnose',
    ],
    list.map((row) => {
      const state = props.outcomes[row.key]
      const outcome = state?.status ?? ''
      const diagnostic = state?.issue?.message ?? row.issue?.message ?? ''
      const channel =
        row.effectiveAudience === 'company'
          ? 'Unternehmens-Pool'
          : row.effectiveAudience === 'marketplace'
            ? 'Stellenbörse'
            : ''
      const notes = [
        row.matches.length ? `${row.matches.length} Duplikat(e)` : '',
        row.parallel ? 'Parallel' : '',
        row.companyMismatch ? 'Unternehmensabweichung' : '',
      ]
        .filter(Boolean)
        .join(', ')
      return [
        row.title,
        row.name,
        row.companyName ?? row.sourceCompany ?? props.globalCompanyName ?? '',
        channel,
        row.effectiveAssigneeName ?? row.person ?? '',
        props.actions[row.key] ?? 'skip',
        props.enabledKeys.has(row.key) ? 'Ja' : 'Nein',
        notes,
        outcome,
        diagnostic,
      ]
    }),
  )
}

function onBulkAssigneeChange(value: string) {
  if (!value) {
    emit('updateBulkAssignee', null)
    return
  }
  const found = bulkLecturerOptions.value.find((person) => person.id === value)
  if (found) emit('updateBulkAssignee', { id: found.id, display_name: found.display_name })
}

function onBulkActionChange(value: string | undefined) {
  if (
    value === 'skip' ||
    value === 'template' ||
    value === 'draft' ||
    value === 'publish' ||
    value === 'assign'
  ) {
    bulkAction.value = value
  }
}

function onBulkAudienceChange(value: string | undefined) {
  if (value === 'company' || value === 'marketplace') {
    bulkAudience.value = value
    if (value === 'company') bulkRequiresContract.value = false
  }
}

function currentTargetKeys(): ReadonlySet<string> | undefined {
  return selectedKeys.value.length ? new Set(selectedKeys.value) : undefined
}

const hasMeetingRows = computed(() =>
  props.rows.some(
    (row) =>
      props.enabledKeys.has(row.key) &&
      props.outcomes[row.key]?.status !== 'imported' &&
      Boolean(row.needsMeeting),
  ),
)
const bulkMeetingValid = computed(() =>
  bulkCompanyPlatform.value
    ? true
    : Boolean(bulkMeetingUrl.value.trim() && validClassroomUrl(bulkMeetingUrl.value.trim())),
)

function runBulkAssignee() {
  if (!props.bulkAssignee) return
  localFeedback.value = ''
  emit('applyBulkAssignee', currentTargetKeys())
}

function runBulkAssigneeAndAssign() {
  if (!props.bulkAssignee) return
  localFeedback.value = ''
  emit('applyBulkAssigneeAndAssign', currentTargetKeys())
}

function runBulkMeetingLink() {
  if (!bulkMeetingValid.value) return
  localFeedback.value = ''
  emit(
    'applyBulkMeetingLink',
    {
      url: bulkCompanyPlatform.value ? '' : bulkMeetingUrl.value.trim(),
      companyPlatform: bulkCompanyPlatform.value,
    },
    currentTargetKeys(),
  )
}

function runBulkAction() {
  localFeedback.value = ''
  emit('applyBulkAction', currentTargetKeys())
}

function runBulkCopyDuplicates() {
  localFeedback.value = ''
  emit('applyCopyDuplicates', true, currentTargetKeys())
}

function runBulkAudience() {
  localFeedback.value = ''
  emit('applyBulkAudience', bulkAudience.value, bulkRequiresContract.value, currentTargetKeys())
}
</script>

<template>
  <Card v-if="rows.length" accent="lilac" class="grid min-w-0 gap-3 rounded-2xl">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-1.5" aria-label="Import-Kennzahlen">
        <Badge variant="outline" class="tabular-nums">Gesamt: {{ kpis.total }}</Badge>
        <Badge variant="secondary" class="tabular-nums">Bereit: {{ kpis.ready }}</Badge>
        <Badge v-if="selectedKeys.length" variant="info" class="tabular-nums">
          Markiert: {{ selectedKeys.length }}
        </Badge>
        <Badge v-if="kpis.imported" variant="success" class="tabular-nums">
          Importiert: {{ kpis.imported }}
        </Badge>
        <Badge v-if="kpis.failed" variant="destructive" class="tabular-nums">
          Fehlgeschlagen: {{ kpis.failed }}
        </Badge>
      </div>
      <Button
        size="sm"
        variant="outline"
        shape="pill"
        :disabled="!filteredRows.length"
        @click="exportReviewCsv"
      >
        <Download class="size-3.5" aria-hidden="true" />
        {{
          selectedKeys.length
            ? `Auswahl CSV (${selectedKeys.length})`
            : kpis.imported || kpis.failed
              ? 'Ergebnis CSV'
              : 'Übersicht CSV'
        }}
      </Button>
    </div>
    <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
      <SearchField
        v-model="reviewSearch"
        label="Prüfliste durchsuchen"
        placeholder="Titel, Datei, Unternehmen oder Dozent"
      />
      <Select v-model="statusFilter" aria-label="Prüfstatus filtern">
        <option value="all">Alle Einträge</option>
        <option value="ready">Bereit</option>
        <option value="attention">Mit Hinweisen / Konflikten</option>
        <option value="skip">Übersprungen</option>
        <option value="imported">Importiert</option>
        <option value="failed">Fehlgeschlagen</option>
      </Select>
    </div>
    <ActiveFilterChips :chips="activeFilterChips" @remove="removeFilterChip" @reset="resetReviewFilters" />
  </Card>

  <Card
    v-if="staff && matches !== null && hasEnabledRows && !locked"
    accent="lilac"
    class="grid min-w-0 gap-3 rounded-2xl"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <Badge variant="secondary" class="tabular-nums">
          {{ selectedKeys.length ? `${selectedKeys.length} markiert` : `${enabledKeys.size} bereit` }}
        </Badge>
        <Button size="sm" variant="outline" shape="pill" @click="selectAllVisible">Alle sichtbaren</Button>
        <Button v-if="selectedKeys.length" size="sm" variant="ghost" shape="pill" @click="clearSelection">
          Auswahl aufheben
        </Button>
        <Button
          v-if="duplicateCount > 0"
          size="sm"
          variant="outline"
          shape="pill"
          @click="runBulkCopyDuplicates"
        >
          Duplikate als Kopie ({{ duplicateCount }})
        </Button>
      </div>
    </div>

    <Disclosure
      v-model:open="bulkOpen"
      label="Stapelaktionen"
      class="border-t border-hairline/70 pt-2"
      trigger-class="text-sm font-semibold"
      content-class="grid min-w-0 gap-4 pt-3"
    >
      <div v-if="hasMeetingRows" class="grid min-w-0 gap-3 border-b border-hairline/80 pb-4">
        <p class="text-sm font-medium">
          {{
            selectedKeys.length
              ? 'Online-Meeting-Link für Auswahl'
              : 'Online-Meeting-Link für passende Online-Kurse'
          }}
        </p>
        <Checkbox v-model="bulkCompanyPlatform">Firmenplattform (externer Zugang)</Checkbox>
        <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
          <FieldLabel v-if="!bulkCompanyPlatform" label="Meeting-Link (HTTPS)">
            <Input v-model="bulkMeetingUrl" type="url" placeholder="https://teams.microsoft.com/..." />
          </FieldLabel>
          <p v-else class="text-xs text-muted-foreground">Der Zugang wird auf „Firmenplattform“ gesetzt.</p>
          <Button variant="outline" shape="pill" :disabled="!bulkMeetingValid" @click="runBulkMeetingLink">
            {{
              selectedKeys.length
                ? `Meeting-Link übernehmen (${selectedKeys.length})`
                : 'Meeting-Link für passende übernehmen'
            }}
          </Button>
        </div>
        <p v-if="!bulkCompanyPlatform && bulkMeetingUrl && !bulkMeetingValid" class="text-xs text-danger">
          Bitte eine gültige HTTPS-Meeting-URL eingeben oder „Firmenplattform“ wählen.
        </p>
      </div>

      <div
        v-if="canManageOffers && hasAudienceEditableRows"
        class="grid min-w-0 gap-3 border-b border-hairline/80 pb-4"
      >
        <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
          <FieldLabel :label="selectedKeys.length ? 'Kanal für markierte Kurse' : 'Kanal für passende Kurse'">
            <Select :model-value="bulkAudience" @update:model-value="onBulkAudienceChange">
              <option value="company">Unternehmens-Pool</option>
              <option value="marketplace">Stellenbörse</option>
            </Select>
          </FieldLabel>
          <Button variant="outline" shape="pill" @click="runBulkAudience">
            {{
              selectedKeys.length
                ? `Kanal für Auswahl (${selectedKeys.length})`
                : 'Kanal für passende übernehmen'
            }}
          </Button>
        </div>
        <Checkbox v-if="bulkAudience === 'marketplace'" v-model="bulkRequiresContract">
          Vertrag erforderlich (für Stellenbörse)
        </Checkbox>
      </div>

      <div
        v-if="canManageOffers && hasAssignableRows"
        class="grid min-w-0 gap-3 border-b border-hairline/80 pb-4"
      >
        <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
          <FieldLabel label="Dozierende suchen (global)">
            <Input
              v-model="lecturerSearch"
              placeholder="Name eingeben …"
              @keydown.enter.prevent="emit('searchLecturers')"
            />
          </FieldLabel>
          <Button variant="tinted" shape="pill" :disabled="lecturersBusy" @click="emit('searchLecturers')">
            <LoaderCircle v-if="lecturersBusy" class="size-4 motion-safe:animate-spin" aria-hidden="true" />
            <Search v-else class="size-4" aria-hidden="true" />
            {{ lecturersLoaded ? 'Aktualisieren' : 'Dozierende laden' }}
          </Button>
        </div>

        <Checkbox v-model="lecturerRosterOnly" :disabled="lecturersBusy">
          Nur Unternehmens-Pool anzeigen
        </Checkbox>

        <TransferDiagnostic v-if="lecturersIssue" :issue="lecturersIssue" />

        <div class="grid min-w-0 gap-3">
          <FieldLabel label="Dozent für Zuweisung (global)">
            <Select
              :model-value="bulkAssignee?.id ?? ''"
              :disabled="lecturersBusy"
              @update:model-value="onBulkAssigneeChange($event ?? '')"
            >
              <option value="">Keinen globalen Dozenten wählen</option>
              <option v-for="person in bulkLecturerOptions" :key="person.id" :value="person.id">
                {{ person.display_name }}
              </option>
            </Select>
          </FieldLabel>
          <div class="flex flex-wrap gap-2">
            <Button variant="outline" shape="pill" :disabled="!bulkAssignee" @click="runBulkAssignee">
              {{
                selectedKeys.length
                  ? `Dozent für Auswahl (${selectedKeys.length})`
                  : 'Dozent für alle übernehmen'
              }}
            </Button>
            <Button variant="brand" shape="pill" :disabled="!bulkAssignee" @click="runBulkAssigneeAndAssign">
              <UserCheck class="size-4" aria-hidden="true" />
              {{ selectedKeys.length ? `Direkt zuweisen (${selectedKeys.length})` : 'Alle direkt zuweisen' }}
            </Button>
          </div>
        </div>
      </div>

      <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
        <FieldLabel
          :label="selectedKeys.length ? 'Aktion für markierte Kurse' : 'Aktion für alle passenden Kurse'"
        >
          <Select :model-value="bulkAction" @update:model-value="onBulkActionChange">
            <option value="skip">Überspringen</option>
            <option value="template">Als Vorlage übernehmen</option>
            <option value="draft">Als Entwurf übernehmen</option>
            <option v-if="canManageOffers" value="publish">
              Direkt veröffentlichen (Kanal gemäß Einstellung)
            </option>
            <option v-if="canManageOffers" value="assign">
              Direkt / zwangsweise einem Dozenten zuweisen
            </option>
          </Select>
        </FieldLabel>
        <Button variant="tinted" shape="pill" @click="runBulkAction">
          {{
            selectedKeys.length
              ? `Für Auswahl übernehmen (${selectedKeys.length})`
              : 'Für alle passenden Kurse übernehmen'
          }}
        </Button>
      </div>
    </Disclosure>

    <p v-if="activeFeedback" class="text-xs text-muted-foreground" role="status">{{ activeFeedback }}</p>
  </Card>

  <div v-for="row in filteredRows" :key="row.key" class="flex min-w-0 items-start gap-2">
    <Checkbox
      v-if="
        staff &&
        matches !== null &&
        enabledKeys.has(row.key) &&
        outcomes[row.key]?.status !== 'imported' &&
        !locked
      "
      class="mt-3 shrink-0"
      :model-value="selectedSet.has(row.key)"
      :aria-label="row.title + ' für Stapelaktion auswählen'"
      @update:model-value="toggleRowSelection(row.key, Boolean($event))"
    />
    <div class="min-w-0 flex-1">
      <ExchangeEntry
        :row="row"
        :state="outcomes[row.key]"
        :staff="staff"
        :enabled="enabledKeys.has(row.key) && outcomes[row.key]?.status !== 'imported'"
        :reviewed="matches !== null"
        :locked="locked || outcomes[row.key]?.status === 'imported'"
        :company-options="companyOptions"
        :company-override="companyOverrides[row.key] ?? ''"
        :global-company-name="globalCompanyName"
        :lecturers="lecturersForRow(row)"
        :lecturers-busy="lecturersBusy"
        :lecturers-loaded="lecturersLoaded"
        :action="actions[row.key] ?? 'skip'"
        :copy="copies[row.key] ?? false"
        @update:action="$emit('updateAction', row.key, $event)"
        @update:copy="$emit('updateCopy', row.key, $event)"
        @update:company-override="$emit('updateCompany', row.key, $event)"
        @update:assignee="$emit('updateAssignee', row.key, $event)"
        @update:audience="$emit('updateAudience', row.key, $event)"
        @update:requires-contract="$emit('updateRequiresContract', row.key, $event)"
        @update:meeting-link="$emit('updateMeetingLink', row.key, $event)"
        @load-lecturers="$emit('searchLecturers')"
        @preview="$emit('preview', $event)"
      />
    </div>
  </div>
  <ExchangeCommitCard
    v-if="showCommit"
    v-model:approved="approved"
    :committing="committing"
    :commit-count="commitCount"
    :complete="complete"
    :busy="busy"
    :has-plan="hasPlan"
    @apply="$emit('apply')"
    @reset="$emit('reset')"
  />
</template>
