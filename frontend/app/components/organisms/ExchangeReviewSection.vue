<script setup lang="ts">
import { computed } from 'vue'
import { LoaderCircle, Search, SlidersHorizontal } from 'lucide-vue-next'
import type { CourseJsonExistingMatch } from '../../../shared/courses/course-json-batch-existing'
import type { ExchangeLecturerCandidate } from '~/lib/course-exchange'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import type {
  Destination,
  ExchangeAction,
  ExchangeAssignee,
  ReviewRow,
  RowState,
} from '~/lib/exchange-review'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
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
  lecturersBusy: boolean
  lecturersLoaded: boolean
  lecturersIssue?: ExchangeDiagnostic
  bulkAssignee: ExchangeAssignee | null
  bulkFeedback: string
  showCommit: boolean
  committing: boolean
  commitCount: number
  busy: boolean
  hasPlan: boolean
}>()

const approved = defineModel<boolean>('approved', { required: true })
const bulkAction = defineModel<ExchangeAction>('bulkAction', { required: true })
const lecturerSearch = defineModel<string>('lecturerSearch', { required: true })
const lecturerRosterOnly = defineModel<boolean>('lecturerRosterOnly', { required: true })

const emit = defineEmits<{
  updateAction: [key: string, value: string]
  updateCopy: [key: string, value: boolean]
  updateCompany: [key: string, value: string]
  updateAssignee: [key: string, value: ExchangeAssignee | null]
  updateBulkAssignee: [value: ExchangeAssignee | null]
  applyBulkAssignee: []
  applyBulkAction: []
  searchLecturers: []
  preview: [key: string]
  apply: []
  reset: []
}>()

const hasEnabledRows = computed(() => props.rows.some((row) => props.enabledKeys.has(row.key)))
const hasAssignableRows = computed(() =>
  props.rows.some((row) => props.enabledKeys.has(row.key) && row.canAssign),
)
const bulkLecturerOptions = computed(() => {
  const chosen = props.bulkAssignee
  if (!chosen || props.lecturers.some((person) => person.id === chosen.id)) return props.lecturers
  return [{ id: chosen.id, display_name: chosen.display_name }, ...props.lecturers]
})

function onBulkAssigneeChange(value: string) {
  if (!value) {
    emit('updateBulkAssignee', null)
    return
  }
  const found = bulkLecturerOptions.value.find((person) => person.id === value)
  if (found) emit('updateBulkAssignee', { id: found.id, display_name: found.display_name })
}

function onBulkActionChange(value: string | undefined) {
  if (value === 'skip' || value === 'draft' || value === 'publish' || value === 'assign') {
    bulkAction.value = value
  }
}
</script>

<template>
  <Card
    v-if="staff && matches !== null && hasEnabledRows && !locked"
    accent="lilac"
    class="grid min-w-0 gap-4 rounded-2xl"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="flex items-center gap-2 font-display text-base font-semibold tracking-tight">
        <SlidersHorizontal class="size-4 text-tone" aria-hidden="true" />Stapelaktionen
      </h3>
      <Badge variant="secondary">{{ enabledKeys.size }} bereit</Badge>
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
            @keydown.enter.prevent="$emit('searchLecturers')"
          />
        </FieldLabel>
        <Button variant="tinted" shape="pill" :disabled="lecturersBusy" @click="$emit('searchLecturers')">
          <LoaderCircle v-if="lecturersBusy" class="size-4 motion-safe:animate-spin" aria-hidden="true" />
          <Search v-else class="size-4" aria-hidden="true" />
          {{ lecturersLoaded ? 'Aktualisieren' : 'Dozierende laden' }}
        </Button>
      </div>

      <Checkbox v-model="lecturerRosterOnly" :disabled="lecturersBusy">
        Nur Unternehmens-Pool anzeigen
      </Checkbox>

      <TransferDiagnostic v-if="lecturersIssue" :issue="lecturersIssue" />

      <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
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
        <Button variant="outline" shape="pill" :disabled="!bulkAssignee" @click="$emit('applyBulkAssignee')">
          Dozent für alle übernehmen
        </Button>
      </div>
    </div>

    <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
      <FieldLabel label="Aktion für alle passenden Kurse">
        <Select :model-value="bulkAction" @update:model-value="onBulkActionChange">
          <option value="skip">Überspringen</option>
          <option value="draft">Als Entwurf übernehmen</option>
          <option v-if="canManageOffers" value="publish">Direkt in Stellenbörse veröffentlichen</option>
          <option v-if="canManageOffers" value="assign">Direkt / zwangsweise einem Dozenten zuweisen</option>
        </Select>
      </FieldLabel>
      <Button variant="tinted" shape="pill" @click="$emit('applyBulkAction')">
        Für alle passenden Kurse übernehmen
      </Button>
    </div>

    <p v-if="bulkFeedback" class="text-xs text-muted-foreground" role="status">{{ bulkFeedback }}</p>
  </Card>

  <ExchangeEntry
    v-for="row in rows"
    :key="row.key"
    :row="row"
    :state="outcomes[row.key]"
    :staff="staff"
    :enabled="enabledKeys.has(row.key)"
    :reviewed="matches !== null"
    :locked="locked"
    :company-options="companyOptions"
    :company-override="companyOverrides[row.key] ?? ''"
    :global-company-name="globalCompanyName"
    :lecturers="lecturers"
    :lecturers-busy="lecturersBusy"
    :lecturers-loaded="lecturersLoaded"
    :action="actions[row.key] ?? 'skip'"
    :copy="copies[row.key] ?? false"
    @update:action="$emit('updateAction', row.key, $event)"
    @update:copy="$emit('updateCopy', row.key, $event)"
    @update:company-override="$emit('updateCompany', row.key, $event)"
    @update:assignee="$emit('updateAssignee', row.key, $event)"
    @load-lecturers="$emit('searchLecturers')"
    @preview="$emit('preview', $event)"
  />
  <ExchangeCommitCard
    v-if="showCommit"
    v-model:approved="approved"
    :committing="committing"
    :commit-count="commitCount"
    :busy="busy"
    :has-plan="hasPlan"
    @apply="$emit('apply')"
    @reset="$emit('reset')"
  />
</template>
