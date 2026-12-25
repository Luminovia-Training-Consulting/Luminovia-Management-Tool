<script setup lang="ts">
import { computed, ref } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import type { CreatorSnapshot, CreatorOptions } from '~/lib/course-creator'
import type { SlotDraft } from '~/lib/course-planning'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
const props = defineProps<{
  options: CreatorOptions
  academy: boolean
  enquiry: boolean
  locked: boolean
  status: string
  saving: boolean
}>()
const emit = defineEmits<{ save: []; create: []; search: [org: string, title: string] }>()
const data = defineModel<CreatorSnapshot>({ required: true })
const step = ref(0)
const steps = ['Inhalt', 'Durchführung', 'Prüfen']
const run = computed(() => data.value.run)
const content = computed(() => data.value.content)
const org = ref('')
const title = ref('')
const templates = computed(() =>
  props.options.templates.filter(
    (t) => !t.owner_organisation_id || t.owner_organisation_id === run.value.organisation_id,
  ),
)
const organisation = computed(() =>
  props.options.organisations.find((item) => item.id === run.value.organisation_id),
)
const selected = computed(() => templates.value.find((item) => item.id === run.value.template_id))
const organisationItems = computed(() => [
  selectItem(props.academy ? 'Bitte auswählen' : 'Ohne Organisation', '', props.academy),
  ...props.options.organisations.map((row) => selectItem(row.name, row.id)),
])
const templateItems = computed(() => [
  selectItem('Neue Vorlage anlegen', ''),
  ...templates.value.map((row) => selectItem(row.title, row.id)),
])
const deliveryItems = [selectItem('Online', 'online'), selectItem('Vor Ort', 'onsite')]
const languageItems = [
  selectItem('Nicht festgelegt', ''),
  selectItem('Deutsch', 'de'),
  selectItem('Englisch', 'en'),
]
const validContent = computed(
  () =>
    (!run.value.organisation_id ? !props.academy : !!organisation.value) &&
    (run.value.template_id ? !!selected.value : !!content.value.title.trim()),
)
const slots = computed<SlotDraft[]>({
  get: () =>
    run.value.sessions.map((item) => ({
      start: item.starts_at,
      end: item.ends_at,
      ...(item.source_session_id ? { source: item.source_session_id } : {}),
    })),
  set: (items) =>
    (run.value.sessions = items.map((item) => ({
      starts_at: item.start,
      ends_at: item.end,
      ...('source' in item && typeof item.source === 'string' ? { source_session_id: item.source } : {}),
    }))),
})
function organisationChanged(value: unknown) {
  run.value.organisation_id = fromSelectValue(value)
  run.value.template_id = ''
  run.value.operational_preset = null
}
function updateDelivery(value: unknown) {
  if (value === 'online' || value === 'onsite') {
    run.value.delivery_type = value
    overrideDelivery()
  }
}
function updateLanguage(value: unknown) {
  const next = fromSelectValue(value)
  if (next === '' || next === 'de' || next === 'en') run.value.teaching_language = next
}
function overrideDelivery() {
  if (run.value.operational_preset) run.value.operational_preset.apply_delivery = false
}
function change() {
  if (step.value < 2) step.value++
  else emit('create')
}
</script>
<template>
  <form class="grid min-w-0 gap-4 text-sm" @submit.prevent="change">
    <p class="text-muted" role="status">Schritt {{ step + 1 }} von 3 · {{ steps[step] }}</p>
    <fieldset class="grid min-w-0 gap-3" :disabled="locked">
      <template v-if="step === 0">
        <PortalDisclosure v-if="academy" label="Organisation oder Vorlage suchen">
          <div class="mt-2 grid gap-2">
            <label class="grid gap-1"
              >Organisation suchen<UInput v-model="org" :maxlength="120" class="w-full" /></label
            ><label class="grid gap-1"
              >Vorlage suchen<UInput v-model="title" :maxlength="120" class="w-full" /></label
            ><UButton type="button" color="neutral" variant="outline" @click="emit('search', org, title)"
              >Auswahl laden</UButton
            >
          </div>
        </PortalDisclosure>
        <InfiniteSentinel
          v-if="(options.companyCursor || options.templateCursor) && !locked && !saving"
          @visible="emit('search', '', '')"
        />
        <label class="grid gap-1"
          >Organisation<USelect
            :model-value="toSelectValue(run.organisation_id)"
            :items="organisationItems"
            :disabled="enquiry"
            :required="academy"
            class="w-full"
            @update:model-value="organisationChanged"
        /></label>
        <p v-if="enquiry" class="text-muted">
          Die Organisation stammt aus der Anfrage und bleibt fest zugeordnet.
        </p>
        <label class="grid gap-1"
          >Vorlage<USelect
            :model-value="toSelectValue(run.template_id)"
            :items="templateItems"
            class="w-full"
            @update:model-value="run.template_id = fromSelectValue($event)"
        /></label>
        <p v-if="(run.template_id && !selected) || (run.organisation_id && !organisation)" role="alert">
          Die gespeicherte Auswahl ist nicht geladen. Bitte prüfen.
        </p>
        <template v-if="!run.template_id">
          <label class="grid gap-1"
            >Kurstitel<UInput v-model="content.title" :maxlength="200" required class="w-full"
          /></label>
          <label class="grid gap-1"
            >Beschreibung<UTextarea v-model="content.description" :maxlength="12000" class="w-full"
          /></label>
          <label class="grid gap-1"
            >Lehrplan<UTextarea v-model="content.syllabus" :maxlength="30000" class="w-full"
          /></label>
          <label class="grid gap-1"
            >Voraussetzungen<UTextarea v-model="content.prerequisites" :maxlength="8000" class="w-full"
          /></label>
        </template>
      </template>
      <template v-else-if="step === 1">
        <slot />
        <label class="grid gap-1"
          >Zeitzone<UInput v-model="run.time_zone" required placeholder="Europe/Berlin" class="w-full"
        /></label>
        <label class="grid gap-1"
          >Format<USelect
            :model-value="run.delivery_type"
            :items="deliveryItems"
            class="w-full"
            @update:model-value="updateDelivery"
        /></label>
        <label class="grid gap-1"
          >Veranstaltungsort<UInput
            v-model="run.venue"
            :maxlength="500"
            class="w-full"
            @input="overrideDelivery"
        /></label>
        <label class="grid gap-1"
          >Unterrichtssprache<USelect
            :model-value="toSelectValue(run.teaching_language)"
            :items="languageItems"
            class="w-full"
            @update:model-value="updateLanguage"
        /></label>
        <UCheckbox
          v-if="!academy"
          :model-value="Boolean(run.exam_required)"
          label="Prüfung erforderlich"
          @update:model-value="run.exam_required = $event === true"
        />
        <CourseSessionFields v-model="slots" :time-zone="run.time_zone" :disabled="locked" />
      </template>
      <template v-else>
        <h3 class="wrap-anywhere text-lg font-semibold">{{ selected?.title || content.title }}</h3>
        <p>
          {{ organisation?.name || 'Ohne Organisation' }} ·
          {{ run.delivery_type === 'online' ? 'Online' : 'Vor Ort' }} {{ run.venue }}
        </p>
        <p>Zeitzone · {{ run.time_zone }}</p>
        <ul class="divide-y">
          <li v-for="(slot, i) in slots" :key="i" class="py-2">
            {{ slot.start.replace('T', ' ') }} – {{ slot.end.replace('T', ' ') }}
          </li>
        </ul>
        <p v-if="enquiry">Beim Anlegen wird die Anfrage mit dem Kurs verknüpft.</p>
        <p>Der Kurs bleibt bis zur Veröffentlichung ein Entwurf.</p>
      </template>
      <div class="flex flex-wrap gap-2">
        <UButton v-if="step" type="button" color="neutral" variant="outline" @click="step--">Zurück</UButton>
        <UButton type="submit" color="primary" variant="solid" :disabled="!validContent">{{
          step === 2 ? 'Kurs anlegen' : 'Weiter'
        }}</UButton>
        <UButton type="button" color="neutral" variant="ghost" :disabled="saving" @click="emit('save')"
          >Entwurf speichern</UButton
        >
      </div>
    </fieldset>
    <p role="status" class="text-muted">{{ status }}</p>
  </form>
</template>
