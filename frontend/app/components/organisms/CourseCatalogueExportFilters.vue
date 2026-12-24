<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import type { CatalogueScope, CourseCatalogueExportFilters } from '~/lib/course-catalogue-export'
import { courseStatus, courseTitle, type CourseSummary } from '~/lib/course-library'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { templateName } from '~/lib/template-library'

const props = defineProps<{
  scope: CatalogueScope
  disabled: boolean
}>()

const filters = defineModel<CourseCatalogueExportFilters>({ required: true })

defineEmits<{
  toggleRun: [id: string, checked: boolean]
  toggleTemplate: [id: string, checked: boolean]
  selectAll: []
  clearSelection: []
}>()

const isManagement = computed(() => props.scope.role === 'management')
const allowTemplates = computed(() => props.scope.role !== 'lecturer')
const showCompanyFilter = computed(() => isManagement.value || props.scope.allowedCompanies.length > 1)

const selectionModeItems: PortalSelectItem[] = [
  { label: 'Nach Filtern exportieren', value: 'filtered' },
  { label: 'Einzelne Einträge auswählen', value: 'manual' },
]

const statusItems = computed<PortalSelectItem[]>(() => [
  { label: 'Alle aktiven Kurse', value: 'all' },
  { label: 'Entwürfe', value: 'draft' },
  { label: 'Veröffentlicht', value: 'published' },
  { label: 'Offene Aufträge', value: 'openOffer' },
  { label: 'Belegte / besetzte Kurse', value: 'filledOffer' },
  ...(isManagement.value
    ? [
        { label: 'Alle inkl. archiviert', value: 'allWithArchived' },
        { label: 'Nur archiviert', value: 'archived' },
      ]
    : []),
])

const companyItems = computed<PortalSelectItem[]>(() => [
  selectItem('Alle erlaubten Unternehmen', ''),
  ...props.scope.allowedCompanies.map((org) => selectItem(org.name, org.id)),
])

function update<K extends keyof CourseCatalogueExportFilters>(
  key: K,
  value: CourseCatalogueExportFilters[K],
) {
  const next = { ...filters.value, [key]: value }
  if (key === 'includeOffers' && !value) next.includeAssignee = false
  filters.value = next
}
</script>

<template>
  <div class="grid min-w-0 gap-4 text-sm">
    <div class="grid gap-3 sm:grid-cols-2">
      <label class="grid gap-1 font-medium">
        Auswahlmodus
        <USelect
          :model-value="filters.selectionMode"
          :items="selectionModeItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="disabled"
          @update:model-value="update('selectionMode', $event === 'manual' ? 'manual' : 'filtered')"
        />
      </label>

      <label v-if="filters.selectionMode === 'filtered'" class="grid gap-1 font-medium">
        Statusfilter
        <USelect
          :model-value="filters.status"
          :items="statusItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="disabled"
          @update:model-value="
            update('status', (fromSelectValue($event) || 'all') as CourseCatalogueExportFilters['status'])
          "
        />
      </label>
    </div>

    <div v-if="filters.selectionMode === 'filtered'" class="grid gap-3 sm:grid-cols-2">
      <SearchField
        :model-value="filters.search"
        label="Suche"
        placeholder="Titel, Firma oder Ort"
        :disabled="disabled"
        @update:model-value="update('search', $event)"
      />
      <label v-if="showCompanyFilter" class="grid gap-1 font-medium">
        Unternehmen
        <USelect
          :model-value="toSelectValue(filters.companyId)"
          :items="companyItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="disabled"
          @update:model-value="update('companyId', fromSelectValue($event))"
        />
      </label>
    </div>

    <div class="grid gap-1 border-y border-hairline py-2">
      <p class="text-xs font-medium text-muted-foreground">Exportumfang</p>
      <UCheckbox
        :model-value="filters.includeCourses"
        label="Kurse / Durchführungen"
        :disabled="disabled"
        @update:model-value="update('includeCourses', $event === true)"
      />
      <UCheckbox
        v-if="allowTemplates"
        :model-value="filters.includeTemplates"
        label="Kursvorlagen"
        :disabled="disabled"
        @update:model-value="update('includeTemplates', $event === true)"
      />
      <template v-if="isManagement">
        <UCheckbox
          v-if="scope.canPrepareOffers"
          :model-value="filters.includeOffers"
          label="Aufträge einbeziehen"
          :disabled="disabled"
          @update:model-value="update('includeOffers', $event === true)"
        />
        <UCheckbox
          v-if="scope.canPrepareOffers && filters.includeOffers"
          :model-value="filters.includeAssignee"
          label="Zugewiesene Lehrkräfte einbeziehen"
          :disabled="disabled"
          @update:model-value="update('includeAssignee', $event === true)"
        />
        <UCheckbox
          :model-value="filters.includeBudget"
          label="Planungsbudget einbeziehen"
          :disabled="disabled"
          @update:model-value="update('includeBudget', $event === true)"
        />
        <UCheckbox
          :model-value="filters.includeMaterials"
          label="Freigegebene Anhänge einbeziehen"
          :disabled="disabled"
          @update:model-value="update('includeMaterials', $event === true)"
        />
      </template>
    </div>

    <section v-if="filters.selectionMode === 'manual'" class="grid gap-3">
      <div class="flex flex-wrap items-center gap-2">
        <UButton size="sm" color="neutral" variant="outline" :disabled="disabled" @click="$emit('selectAll')">
          Alle auswählen
        </UButton>
        <UButton
          size="sm"
          color="neutral"
          variant="ghost"
          :disabled="disabled"
          @click="$emit('clearSelection')"
        >
          Auswahl leeren
        </UButton>
      </div>

      <div v-if="filters.includeCourses" class="grid gap-2">
        <h3 class="text-xs font-semibold text-muted-foreground">Kurse ({{ scope.runs.length }})</h3>
        <div
          v-if="scope.runs.length"
          class="grid max-h-48 gap-1 overflow-y-auto rounded-lg border border-hairline p-2"
        >
          <UCheckbox
            v-for="run in scope.runs"
            :key="run.id"
            :model-value="filters.selectedRunIds.includes(run.id)"
            :disabled="disabled"
            @update:model-value="$emit('toggleRun', run.id, $event === true)"
          >
            <template #label>
              <span class="font-medium wrap-anywhere">{{ courseTitle(run as CourseSummary) }}</span>
              <UBadge color="neutral" variant="outline" class="ms-2">{{
                courseStatus(run as CourseSummary)
              }}</UBadge>
            </template>
          </UCheckbox>
        </div>
        <p v-else class="text-xs text-muted-foreground">Keine exportierbaren Kurse vorhanden.</p>
      </div>

      <div v-if="allowTemplates && filters.includeTemplates" class="grid gap-2">
        <h3 class="text-xs font-semibold text-muted-foreground">
          Kursvorlagen ({{ scope.templates.length }})
        </h3>
        <div
          v-if="scope.templates.length"
          class="grid max-h-40 gap-1 overflow-y-auto rounded-lg border border-hairline p-2"
        >
          <UCheckbox
            v-for="tpl in scope.templates"
            :key="tpl.id"
            :model-value="filters.selectedTemplateIds.includes(tpl.id)"
            :disabled="disabled"
            @update:model-value="$emit('toggleTemplate', tpl.id, $event === true)"
          >
            <template #label>
              <span class="font-medium wrap-anywhere">{{ templateName(tpl) }}</span>
              <UBadge v-if="tpl.archived_at" color="neutral" variant="soft" class="ms-2">Archiviert</UBadge>
            </template>
          </UCheckbox>
        </div>
        <p v-else class="text-xs text-muted-foreground">Keine exportierbaren Vorlagen vorhanden.</p>
      </div>
    </section>
  </div>
</template>
