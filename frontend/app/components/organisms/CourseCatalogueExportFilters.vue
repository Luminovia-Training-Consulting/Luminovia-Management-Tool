<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import type { CatalogueScope, CourseCatalogueExportFilters } from '~/lib/course-catalogue-export'
import { courseStatus, courseTitle, type CourseSummary } from '~/lib/course-library'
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
        <Select
          :model-value="filters.selectionMode"
          :disabled="disabled"
          @update:model-value="update('selectionMode', $event === 'manual' ? 'manual' : 'filtered')"
        >
          <option value="filtered">Nach Filtern exportieren</option>
          <option value="manual">Einzelne Einträge auswählen</option>
        </Select>
      </label>

      <label v-if="filters.selectionMode === 'filtered'" class="grid gap-1 font-medium">
        Statusfilter
        <Select
          :model-value="filters.status"
          :disabled="disabled"
          @update:model-value="update('status', ($event || 'all') as CourseCatalogueExportFilters['status'])"
        >
          <option value="all">Alle aktiven Kurse</option>
          <option value="draft">Entwürfe</option>
          <option value="published">Veröffentlicht</option>
          <option value="openOffer">Offene Aufträge</option>
          <option value="filledOffer">Belegte / besetzte Kurse</option>
          <option v-if="isManagement" value="allWithArchived">Alle inkl. archiviert</option>
          <option v-if="isManagement" value="archived">Nur archiviert</option>
        </Select>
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
        <Select
          :model-value="filters.companyId"
          :disabled="disabled"
          @update:model-value="update('companyId', $event ?? '')"
        >
          <option value="">Alle erlaubten Unternehmen</option>
          <option v-for="org in scope.allowedCompanies" :key="org.id" :value="org.id">
            {{ org.name }}
          </option>
        </Select>
      </label>
    </div>

    <div class="grid gap-1 border-y border-hairline py-2">
      <p class="text-xs font-medium text-muted-foreground">Exportumfang</p>
      <Checkbox
        :model-value="filters.includeCourses"
        :disabled="disabled"
        @update:model-value="update('includeCourses', $event)"
        >Kurse / Durchführungen</Checkbox
      >
      <Checkbox
        v-if="allowTemplates"
        :model-value="filters.includeTemplates"
        :disabled="disabled"
        @update:model-value="update('includeTemplates', $event)"
        >Kursvorlagen</Checkbox
      >
      <template v-if="isManagement">
        <Checkbox
          v-if="scope.canPrepareOffers"
          :model-value="filters.includeOffers"
          :disabled="disabled"
          @update:model-value="update('includeOffers', $event)"
          >Aufträge einbeziehen</Checkbox
        >
        <Checkbox
          v-if="scope.canPrepareOffers && filters.includeOffers"
          :model-value="filters.includeAssignee"
          :disabled="disabled"
          @update:model-value="update('includeAssignee', $event)"
          >Zugewiesene Lehrkräfte einbeziehen</Checkbox
        >
        <Checkbox
          :model-value="filters.includeBudget"
          :disabled="disabled"
          @update:model-value="update('includeBudget', $event)"
          >Planungsbudget einbeziehen</Checkbox
        >
        <Checkbox
          :model-value="filters.includeMaterials"
          :disabled="disabled"
          @update:model-value="update('includeMaterials', $event)"
          >Freigegebene Anhänge einbeziehen</Checkbox
        >
      </template>
    </div>

    <section v-if="filters.selectionMode === 'manual'" class="grid gap-3">
      <div class="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" :disabled="disabled" @click="$emit('selectAll')">
          Alle auswählen
        </Button>
        <Button size="sm" variant="ghost" :disabled="disabled" @click="$emit('clearSelection')">
          Auswahl leeren
        </Button>
      </div>

      <div v-if="filters.includeCourses" class="grid gap-2">
        <h3 class="text-xs font-semibold text-muted-foreground">Kurse ({{ scope.runs.length }})</h3>
        <div
          v-if="scope.runs.length"
          class="grid max-h-48 gap-1 overflow-y-auto rounded-lg border border-hairline p-2"
        >
          <Checkbox
            v-for="run in scope.runs"
            :key="run.id"
            :model-value="filters.selectedRunIds.includes(run.id)"
            :disabled="disabled"
            @update:model-value="$emit('toggleRun', run.id, $event)"
          >
            <span class="font-medium wrap-anywhere">{{ courseTitle(run as CourseSummary) }}</span>
            <Badge variant="outline" class="ms-2">{{ courseStatus(run as CourseSummary) }}</Badge>
          </Checkbox>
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
          <Checkbox
            v-for="tpl in scope.templates"
            :key="tpl.id"
            :model-value="filters.selectedTemplateIds.includes(tpl.id)"
            :disabled="disabled"
            @update:model-value="$emit('toggleTemplate', tpl.id, $event)"
          >
            <span class="font-medium wrap-anywhere">{{ templateName(tpl) }}</span>
            <Badge v-if="tpl.archived_at" variant="secondary" class="ms-2">Archiviert</Badge>
          </Checkbox>
        </div>
        <p v-else class="text-xs text-muted-foreground">Keine exportierbaren Vorlagen vorhanden.</p>
      </div>
    </section>
  </div>
</template>
