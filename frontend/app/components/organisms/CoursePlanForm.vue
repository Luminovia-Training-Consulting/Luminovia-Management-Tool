<script setup lang="ts">
import { computed } from 'vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import { templateName, type CourseTemplate } from '~/lib/template-library'
import type { ActiveCompany } from '~/lib/company-directory'
import type { RunDraft } from '~/lib/course-planning'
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
function changeCompany(value?: string) {
  const selected = props.templates.find((t) => t.id === draft.value.template)
  draft.value = {
    ...draft.value,
    company: value ?? '',
    template:
      selected?.owner_organisation_id && selected.owner_organisation_id !== value ? '' : draft.value.template,
  }
}
</script>
<template>
  <fieldset class="grid min-w-0 gap-4 text-sm">
    <template v-if="!editing">
      <label class="grid gap-1.5"
        >Firma
        <Select :required="series" :model-value="draft.company" @update:model-value="changeCompany">
          <option value="">{{ series ? 'Firma auswählen' : 'Ohne Firma' }}</option>
          <option v-for="company in companies" :key="company.id" :value="company.id">
            {{ company.name }}
          </option>
        </Select>
      </label>
      <Button
        v-if="moreCompanies"
        :disabled="loading"
        size="sm"
        variant="outline"
        @click="$emit('moreCompanies')"
        >Weitere Firmen laden</Button
      >
      <label class="grid gap-1.5"
        >Kursvorlage
        <Select v-model="draft.template" required>
          <option value="">Vorlage auswählen</option>
          <option v-for="row in eligible" :key="row.id" :value="row.id">{{ templateName(row) }}</option>
        </Select>
      </label>
      <Button
        v-if="moreTemplates"
        :disabled="loading"
        size="sm"
        variant="outline"
        @click="$emit('moreTemplates')"
        >Weitere Vorlagen laden</Button
      >
      <p v-if="loading" role="status">Auswahl wird geladen …</p>
      <p v-if="!loading && !eligible.length" class="text-muted-foreground">
        Keine passende Vorlage. Bitte die Firma auswählen oder unter Vorlagen eine Kursvorlage anlegen.
      </p>
    </template>
    <label class="grid gap-1.5"
      >Durchführung
      <Select v-model="draft.delivery"
        ><option value="online">Online</option>
        <option value="onsite">Vor Ort</option></Select
      >
    </label>
    <label v-if="draft.delivery === 'onsite'" class="grid gap-1.5"
      >Veranstaltungsort
      <Input v-model="draft.venue" maxlength="500" required />
    </label>
    <template v-if="series">
      <label class="grid gap-1.5"
        >Anzahl der Durchführungen
        <Select v-model="count"
          ><option v-for="n in 11" :key="n" :value="String(n + 1)">{{ n + 1 }}</option></Select
        >
      </label>
      <label class="grid gap-1.5"
        >Abstand in Wochen
        <Select v-model="weeks"
          ><option v-for="n in 52" :key="n" :value="String(n)">{{ n }}</option></Select
        >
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
        <Select v-model="draft.language"
          ><option value="">Keine Angabe</option>
          <option value="de">Deutsch</option>
          <option value="en">Englisch</option></Select
        >
      </label>
      <Button
        v-if="editing"
        variant="outline"
        :aria-pressed="draft.archived"
        @click="draft.archived = !draft.archived"
        >{{ draft.archived ? 'Archiviert · Reaktivieren' : 'Aktiv · Archivieren' }}</Button
      >
    </template>
    <CourseSessionFields v-model="draft.slots" />
  </fieldset>
</template>
