<script setup lang="ts">
import { computed } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import { templateName, type CourseTemplate } from '~/lib/template-library'
import type { ActiveCompany } from '~/lib/company-directory'
import type { RunDraft } from '~/lib/course-planning'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
const props = defineProps<{
  templates: CourseTemplate[]
  companies: ActiveCompany[]
  moreTemplates: boolean
  moreCompanies: boolean
  series: boolean
  editing: boolean
  loading: boolean
}>()
const draft = defineModel<RunDraft>({ required: true })
const count = defineModel<string>('count', { required: true })
const weeks = defineModel<string>('weeks', { required: true })
defineEmits<{ moreTemplates: []; moreCompanies: [] }>()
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
</script>
<template>
  <fieldset class="grid min-w-0 gap-4 text-sm">
    <template v-if="!editing">
      <label class="grid gap-1.5"
        >Firma
        <USelect
          :required="series"
          :model-value="toSelectValue(draft.company)"
          :items="companyItems"
          class="w-full"
          @update:model-value="changeCompany"
        />
      </label>
      <InfiniteSentinel v-if="moreCompanies && !loading" @visible="$emit('moreCompanies')" />
      <label class="grid gap-1.5"
        >Kursvorlage
        <USelect
          :model-value="toSelectValue(draft.template)"
          :items="templateItems"
          required
          class="w-full"
          @update:model-value="draft.template = fromSelectValue($event)"
        />
      </label>
      <InfiniteSentinel v-if="moreTemplates && !loading" @visible="$emit('moreTemplates')" />
      <p v-if="loading" role="status">Auswahl wird geladen …</p>
      <p v-if="!loading && !eligible.length" class="text-muted-foreground">
        Keine passende Vorlage. Bitte die Firma auswählen oder unter Vorlagen eine Kursvorlage anlegen.
      </p>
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
      <p class="text-xs text-muted-foreground">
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
