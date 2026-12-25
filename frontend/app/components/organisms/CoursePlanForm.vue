<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import {
  mergeSlotDrafts,
  type PlannerBlockImporterHandlers,
  type PlannerBlockInsertPayload,
} from '~/lib/planner-blocks'
import { templateName, type CourseTemplate } from '~/lib/template-library'
import type { ActiveCompany } from '~/lib/company-directory'
import type { RunDraft } from '~/lib/course-planning'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

const PlannerBlockImporterModal = defineAsyncComponent(
  () => import('~/components/organisms/PlannerBlockImporterModal.vue'),
)

const props = defineProps<{
  templates: CourseTemplate[]
  companies: ActiveCompany[]
  moreTemplates: boolean
  moreCompanies: boolean
  series: boolean
  editing: boolean
  loading: boolean
  blockImporter?: PlannerBlockImporterHandlers
}>()
const draft = defineModel<RunDraft>({ required: true })
const count = defineModel<string>('count', { required: true })
const weeks = defineModel<string>('weeks', { required: true })
const emit = defineEmits<{ moreTemplates: []; moreCompanies: [] }>()

const importerOpen = ref(false)
const companyOpen = ref(false)
const companySearch = ref('')
const templateOpen = ref(false)
const templateSearch = ref('')
let requestedCompaniesCount = -1
let requestedTemplatesCount = -1

const eligible = computed(() =>
  props.templates.filter(
    (t) => !t.archived_at && (!t.owner_organisation_id || t.owner_organisation_id === draft.value.company),
  ),
)
const companyItems = computed(() => [
  selectItem(props.series ? 'Firma auswählen' : 'Ohne Firma', ''),
  ...props.companies.map((company) => selectItem(company.name, company.id)),
])
const templateItems = computed(() => [
  selectItem('Vorlage auswählen', ''),
  ...eligible.value.map((row) => selectItem(templateName(row), row.id)),
])

function requestMoreCompanies() {
  if (!props.moreCompanies || props.loading || requestedCompaniesCount === props.companies.length) return
  requestedCompaniesCount = props.companies.length
  emit('moreCompanies')
}
function requestMoreTemplates() {
  if (!props.moreTemplates || props.loading || requestedTemplatesCount === props.templates.length) return
  requestedTemplatesCount = props.templates.length
  emit('moreTemplates')
}

watch(companyOpen, (open) => {
  if (open && props.moreCompanies && !props.loading) requestMoreCompanies()
})
watch(companySearch, (term) => {
  if (!term.trim() || !props.moreCompanies || props.loading) return
  const needle = term.trim().toLocaleLowerCase('de')
  const hasMatch = props.companies.some((c) => c.name.toLocaleLowerCase('de').includes(needle))
  if (!hasMatch) requestMoreCompanies()
})
watch(templateOpen, (open) => {
  if (open && props.moreTemplates && !props.loading) requestMoreTemplates()
})
watch(templateSearch, (term) => {
  if (!term.trim() || !props.moreTemplates || props.loading) return
  const needle = term.trim().toLocaleLowerCase('de')
  const hasMatch = eligible.value.some((t) => templateName(t).toLocaleLowerCase('de').includes(needle))
  if (!hasMatch) requestMoreTemplates()
})

const deliveryItems = [selectItem('Online', 'online'), selectItem('Vor Ort', 'onsite')]
const countItems = Array.from({ length: 11 }, (_, i) => selectItem(String(i + 2), String(i + 2)))
const weeksItems = Array.from({ length: 52 }, (_, i) => selectItem(String(i + 1), String(i + 1)))
const languageItems = [
  selectItem('Keine Angabe', ''),
  selectItem('Deutsch', 'de'),
  selectItem('Englisch', 'en'),
]
function changeCompany(value?: unknown) {
  const company = fromSelectValue(value)
  const selected = props.templates.find((t) => t.id === draft.value.template)
  draft.value = {
    ...draft.value,
    company,
    template:
      selected?.owner_organisation_id && selected.owner_organisation_id !== company
        ? ''
        : draft.value.template,
  }
}
function updateDelivery(value: unknown) {
  if (value === 'online' || value === 'onsite') draft.value.delivery = value
}
function updateLanguage(value: unknown) {
  const next = fromSelectValue(value)
  if (next === '' || next === 'de' || next === 'en') draft.value.language = next
}
function applyImportedBlock(payload: PlannerBlockInsertPayload) {
  const next = { ...draft.value }
  if (payload.templateId) next.template = payload.templateId
  if (payload.delivery) next.delivery = payload.delivery
  if (payload.venue !== undefined) next.venue = payload.venue
  if (payload.slots.length) {
    next.slots = mergeSlotDrafts(next.slots, payload.slots, payload.mode)
  }
  draft.value = next
}
</script>
<template>
  <fieldset class="grid min-w-0 gap-4 text-sm">
    <template v-if="!editing">
      <div class="grid gap-1.5">
        <label class="font-medium">Firma</label>
        <USelectMenu
          v-model:open="companyOpen"
          v-model:search-term="companySearch"
          :model-value="toSelectValue(draft.company)"
          :items="companyItems"
          value-key="value"
          label-key="label"
          :loading="loading"
          :placeholder="series ? 'Firma auswählen' : 'Ohne Firma'"
          :search-input="{ placeholder: 'Firma suchen …' }"
          class="w-full"
          @update:model-value="changeCompany"
        >
          <template v-if="moreCompanies" #content-bottom>
            <div class="border-t border-hairline p-1.5">
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                class="w-full justify-center rounded-lg"
                :loading="loading"
                :disabled="loading"
                @click="emit('moreCompanies')"
              >
                Weitere Firmen laden
              </UButton>
            </div>
          </template>
        </USelectMenu>
      </div>
      <div class="grid gap-1.5">
        <label class="font-medium">Kursvorlage</label>
        <USelectMenu
          v-model:open="templateOpen"
          v-model:search-term="templateSearch"
          :model-value="toSelectValue(draft.template)"
          :items="templateItems"
          value-key="value"
          label-key="label"
          :loading="loading"
          placeholder="Vorlage auswählen"
          :search-input="{ placeholder: 'Vorlage suchen …' }"
          class="w-full"
          @update:model-value="draft.template = fromSelectValue($event)"
        >
          <template v-if="moreTemplates" #content-bottom>
            <div class="border-t border-hairline p-1.5">
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                class="w-full justify-center rounded-lg"
                :loading="loading"
                :disabled="loading"
                @click="emit('moreTemplates')"
              >
                Weitere Vorlagen laden
              </UButton>
            </div>
          </template>
        </USelectMenu>
      </div>
      <p v-if="loading" role="status">Auswahl wird geladen …</p>
      <p v-if="!loading && !eligible.length" class="text-muted">
        Keine passende Vorlage. Bitte die Firma auswählen oder unter Vorlagen eine Kursvorlage anlegen.
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-blocks"
          class="rounded-full"
          @click="importerOpen = true"
        >
          Baustein importieren
        </UButton>
      </div>
      <PlannerBlockImporterModal
        v-if="importerOpen"
        v-model:open="importerOpen"
        :organisation-id="draft.company"
        :templates="eligible"
        :companies="companies"
        :handlers="blockImporter"
        @insert="applyImportedBlock"
      />
    </template>
    <label class="grid gap-1.5"
      >Durchführung
      <USelect
        :model-value="draft.delivery"
        :items="deliveryItems"
        class="w-full"
        @update:model-value="updateDelivery"
      />
    </label>
    <label v-if="draft.delivery === 'onsite'" class="grid gap-1.5"
      >Veranstaltungsort
      <UInput v-model="draft.venue" :maxlength="500" required class="w-full" />
    </label>
    <template v-if="series">
      <label class="grid gap-1.5"
        >Anzahl der Durchführungen
        <USelect
          :model-value="count"
          :items="countItems"
          class="w-full"
          @update:model-value="count = fromSelectValue($event)"
        />
      </label>
      <label class="grid gap-1.5"
        >Abstand in Wochen
        <USelect
          :model-value="weeks"
          :items="weeksItems"
          class="w-full"
          @update:model-value="weeks = fromSelectValue($event)"
        />
      </label>
      <p class="text-xs text-muted">
        Lege die Termine der ersten Durchführung fest. Die weiteren Durchführungen übernehmen diese
        Ortszeiten.
      </p>
      <slot />
    </template>
    <template v-else>
      <label class="grid gap-1.5"
        >Unterrichtssprache
        <USelect
          :model-value="toSelectValue(draft.language)"
          :items="languageItems"
          class="w-full"
          @update:model-value="updateLanguage"
        />
      </label>
      <UButton
        v-if="editing"
        type="button"
        color="neutral"
        variant="outline"
        :aria-pressed="draft.archived"
        @click="draft.archived = !draft.archived"
        >{{ draft.archived ? 'Archiviert · Reaktivieren' : 'Aktiv · Archivieren' }}</UButton
      >
    </template>
    <CourseSessionFields v-model="draft.slots" />
  </fieldset>
</template>
