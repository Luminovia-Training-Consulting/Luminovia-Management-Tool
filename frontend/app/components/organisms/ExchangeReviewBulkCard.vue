<script setup lang="ts">
import { computed } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import type { ExchangeLecturerCandidate } from '~/lib/course-exchange'
import { validClassroomUrl } from '~/lib/course-workspace'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import type {
  ExchangeAction,
  ExchangeAssignee,
  ExchangeAudience,
  ExchangeMeetingDraft,
} from '~/lib/exchange-review'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  selectedCount: number
  enabledCount: number
  duplicateCount: number
  hasMeetingRows: boolean
  canManageOffers: boolean
  hasAudienceEditableRows: boolean
  hasAssignableRows: boolean
  lecturers: ExchangeLecturerCandidate[]
  lecturersBusy: boolean
  lecturersLoaded: boolean
  lecturersIssue?: ExchangeDiagnostic
  bulkAssignee: ExchangeAssignee | null
  activeFeedback: string
}>()

const bulkOpen = defineModel<boolean>('bulkOpen', { required: true })
const bulkMeetingUrl = defineModel<string>('bulkMeetingUrl', { required: true })
const bulkCompanyPlatform = defineModel<boolean>('bulkCompanyPlatform', { required: true })
const bulkAction = defineModel<ExchangeAction>('bulkAction', { required: true })
const bulkAudience = defineModel<ExchangeAudience>('bulkAudience', { required: true })
const bulkRequiresContract = defineModel<boolean>('bulkRequiresContract', { required: true })
const lecturerSearch = defineModel<string>('lecturerSearch', { required: true })
const lecturerRosterOnly = defineModel<boolean>('lecturerRosterOnly', { required: true })

const emit = defineEmits<{
  selectAllVisible: []
  clearSelection: []
  updateBulkAssignee: [value: ExchangeAssignee | null]
  applyBulkAssignee: []
  applyBulkAssigneeAndAssign: []
  applyBulkMeetingLink: [draft: ExchangeMeetingDraft]
  applyBulkAction: []
  applyCopyDuplicates: []
  applyBulkAudience: [audience: ExchangeAudience, requiresContract: boolean]
  searchLecturers: []
}>()

const bulkAudienceItems: PortalSelectItem[] = [
  selectItem('Unternehmens-Pool', 'company'),
  selectItem('Stellenbörse', 'marketplace'),
]

const bulkActionItems = computed<PortalSelectItem[]>(() => {
  const items: PortalSelectItem[] = [
    selectItem('Überspringen', 'skip'),
    selectItem('Als Vorlage übernehmen', 'template'),
    selectItem('Als Entwurf übernehmen', 'draft'),
  ]
  if (props.canManageOffers) {
    items.push(
      selectItem('Direkt veröffentlichen (Kanal gemäß Einstellung)', 'publish'),
      selectItem('Direkt / zwangsweise einem Dozenten zuweisen', 'assign'),
    )
  }
  return items
})

const bulkLecturerOptions = computed(() => {
  const chosen = props.bulkAssignee
  if (!chosen || props.lecturers.some((person) => person.id === chosen.id)) return props.lecturers
  return [{ id: chosen.id, display_name: chosen.display_name }, ...props.lecturers]
})

const bulkLecturerItems = computed<PortalSelectItem[]>(() => [
  selectItem('Keinen globalen Dozenten wählen', ''),
  ...bulkLecturerOptions.value.map((person) => selectItem(person.display_name, person.id)),
])

const bulkMeetingValid = computed(() =>
  bulkCompanyPlatform.value
    ? true
    : Boolean(bulkMeetingUrl.value.trim() && validClassroomUrl(bulkMeetingUrl.value.trim())),
)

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

function runBulkMeetingLink() {
  if (!bulkMeetingValid.value) return
  emit('applyBulkMeetingLink', {
    url: bulkCompanyPlatform.value ? '' : bulkMeetingUrl.value.trim(),
    companyPlatform: bulkCompanyPlatform.value,
  })
}
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-3' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <UBadge color="neutral" variant="soft" class="tabular-nums">
          {{ selectedCount ? `${selectedCount} markiert` : `${enabledCount} bereit` }}
        </UBadge>
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="emit('selectAllVisible')"
        >
          Alle sichtbaren
        </UButton>
        <UButton
          v-if="selectedCount"
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          @click="emit('clearSelection')"
        >
          Auswahl aufheben
        </UButton>
        <UButton
          v-if="duplicateCount > 0"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="emit('applyCopyDuplicates')"
        >
          Duplikate als Kopie ({{ duplicateCount }})
        </UButton>
      </div>
    </div>

    <PortalDisclosure
      v-model:open="bulkOpen"
      label="Stapelaktionen"
      class="border-t border-hairline/70 pt-2"
      trigger-class="text-sm font-semibold"
      content-class="grid min-w-0 gap-4 pt-3"
    >
      <div v-if="hasMeetingRows" class="grid min-w-0 gap-3 border-b border-hairline/80 pb-4">
        <p class="text-sm font-medium">
          {{
            selectedCount
              ? 'Online-Meeting-Link für Auswahl'
              : 'Online-Meeting-Link für passende Online-Kurse'
          }}
        </p>
        <UCheckbox
          :model-value="bulkCompanyPlatform"
          label="Firmenplattform (externer Zugang)"
          @update:model-value="bulkCompanyPlatform = $event === true"
        />
        <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
          <FieldLabel v-if="!bulkCompanyPlatform" label="Meeting-Link (HTTPS)">
            <UInput
              v-model="bulkMeetingUrl"
              type="url"
              placeholder="https://teams.microsoft.com/..."
              class="w-full"
            />
          </FieldLabel>
          <p v-else class="text-xs text-muted">Der Zugang wird auf „Firmenplattform“ gesetzt.</p>
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="!bulkMeetingValid"
            @click="runBulkMeetingLink"
          >
            {{
              selectedCount
                ? `Meeting-Link übernehmen (${selectedCount})`
                : 'Meeting-Link für passende übernehmen'
            }}
          </UButton>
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
          <FieldLabel :label="selectedCount ? 'Kanal für markierte Kurse' : 'Kanal für passende Kurse'">
            <USelect
              :model-value="bulkAudience"
              :items="bulkAudienceItems"
              value-key="value"
              label-key="label"
              class="w-full"
              @update:model-value="onBulkAudienceChange(fromSelectValue($event))"
            />
          </FieldLabel>
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="emit('applyBulkAudience', bulkAudience, bulkRequiresContract)"
          >
            {{ selectedCount ? `Kanal für Auswahl (${selectedCount})` : 'Kanal für passende übernehmen' }}
          </UButton>
        </div>
        <UCheckbox
          v-if="bulkAudience === 'marketplace'"
          :model-value="bulkRequiresContract"
          label="Vertrag erforderlich (für Stellenbörse)"
          @update:model-value="bulkRequiresContract = $event === true"
        />
      </div>

      <div
        v-if="canManageOffers && hasAssignableRows"
        class="grid min-w-0 gap-3 border-b border-hairline/80 pb-4"
      >
        <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
          <FieldLabel label="Dozierende suchen (global)">
            <UInput
              v-model="lecturerSearch"
              placeholder="Name eingeben …"
              class="w-full"
              @keydown.enter.prevent="emit('searchLecturers')"
            />
          </FieldLabel>
          <UButton
            color="primary"
            variant="soft"
            class="rounded-full"
            :disabled="lecturersBusy"
            :loading="lecturersBusy"
            :icon="lecturersBusy ? undefined : 'i-lucide-search'"
            @click="emit('searchLecturers')"
          >
            {{ lecturersLoaded ? 'Aktualisieren' : 'Dozierende laden' }}
          </UButton>
        </div>

        <UCheckbox
          :model-value="lecturerRosterOnly"
          label="Nur Unternehmens-Pool anzeigen"
          :disabled="lecturersBusy"
          @update:model-value="lecturerRosterOnly = $event === true"
        />

        <TransferDiagnostic v-if="lecturersIssue" :issue="lecturersIssue" />

        <div class="grid min-w-0 gap-3">
          <FieldLabel label="Dozent für Zuweisung (global)">
            <USelect
              :model-value="toSelectValue(bulkAssignee?.id ?? '')"
              :items="bulkLecturerItems"
              value-key="value"
              label-key="label"
              :disabled="lecturersBusy"
              class="w-full"
              @update:model-value="onBulkAssigneeChange(fromSelectValue($event))"
            />
          </FieldLabel>
          <div class="flex flex-wrap gap-2">
            <UButton
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="!bulkAssignee"
              @click="emit('applyBulkAssignee')"
            >
              {{ selectedCount ? `Dozent für Auswahl (${selectedCount})` : 'Dozent für alle übernehmen' }}
            </UButton>
            <UButton
              color="primary"
              variant="solid"
              icon="i-lucide-user-check"
              class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
              :disabled="!bulkAssignee"
              @click="emit('applyBulkAssigneeAndAssign')"
            >
              {{ selectedCount ? `Direkt zuweisen (${selectedCount})` : 'Alle direkt zuweisen' }}
            </UButton>
          </div>
        </div>
      </div>

      <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
        <FieldLabel :label="selectedCount ? 'Aktion für markierte Kurse' : 'Aktion für alle passenden Kurse'">
          <USelect
            :model-value="bulkAction"
            :items="bulkActionItems"
            value-key="value"
            label-key="label"
            class="w-full"
            @update:model-value="onBulkActionChange(fromSelectValue($event))"
          />
        </FieldLabel>
        <UButton color="primary" variant="soft" class="rounded-full" @click="emit('applyBulkAction')">
          {{
            selectedCount
              ? `Für Auswahl übernehmen (${selectedCount})`
              : 'Für alle passenden Kurse übernehmen'
          }}
        </UButton>
      </div>
    </PortalDisclosure>

    <p v-if="activeFeedback" class="text-xs text-muted" role="status">{{ activeFeedback }}</p>
  </UCard>
</template>
