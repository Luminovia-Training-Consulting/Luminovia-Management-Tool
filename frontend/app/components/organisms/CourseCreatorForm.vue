<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, ref } from 'vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import type { CreatorSnapshot, CreatorOptions } from '~/lib/course-creator'
import type { SlotDraft } from '~/lib/course-planning'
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
function organisationChanged() {
  run.value.template_id = ''
  run.value.operational_preset = null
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
    <p class="text-muted-foreground" role="status">Schritt {{ step + 1 }} von 3 · {{ steps[step] }}</p>
    <fieldset class="grid min-w-0 gap-3" :disabled="locked">
      <template v-if="step === 0">
        <Disclosure v-if="academy" label="Organisation oder Vorlage suchen">
          <div class="mt-2 grid gap-2">
            <label>Organisation suchen<Input v-model="org" maxlength="120" /></label
            ><label>Vorlage suchen<Input v-model="title" maxlength="120" /></label
            ><Button variant="outline" @click="emit('search', org, title)">Auswahl laden</Button>
          </div>
        </Disclosure>
        <Button
          v-if="options.companyCursor || options.templateCursor"
          variant="outline"
          @click="emit('search', '', '')"
          >{{
            options.companyCursor && options.templateCursor
              ? 'Weitere Organisationen und Vorlagen laden'
              : options.companyCursor
                ? 'Weitere Organisationen laden'
                : 'Weitere Vorlagen laden'
          }}</Button
        >
        <label class="grid gap-1"
          >Organisation<Select
            v-model="run.organisation_id"
            :disabled="enquiry"
            :required="academy"
            @change="organisationChanged"
            ><option value="" :disabled="academy">
              {{ academy ? 'Bitte auswählen' : 'Ohne Organisation' }}
            </option>
            <option v-for="row in options.organisations" :key="row.id" :value="row.id">
              {{ row.name }}
            </option></Select
          ></label
        >
        <p v-if="enquiry" class="text-muted-foreground">
          Die Organisation stammt aus der Anfrage und bleibt fest zugeordnet.
        </p>
        <label class="grid gap-1"
          >Vorlage<Select v-model="run.template_id"
            ><option value="">Neue Vorlage anlegen</option>
            <option v-for="row in templates" :key="row.id" :value="row.id">{{ row.title }}</option></Select
          ></label
        >
        <p v-if="(run.template_id && !selected) || (run.organisation_id && !organisation)" role="alert">
          Die gespeicherte Auswahl ist nicht geladen. Bitte prüfen.
        </p>
        <template v-if="!run.template_id">
          <label class="grid gap-1"
            >Kurstitel<Input v-model="content.title" maxlength="200" required
          /></label>
          <label class="grid gap-1"
            >Beschreibung<Textarea v-model="content.description" maxlength="12000"
          /></label>
          <label class="grid gap-1">Lehrplan<Textarea v-model="content.syllabus" maxlength="30000" /></label>
          <label class="grid gap-1"
            >Voraussetzungen<Textarea v-model="content.prerequisites" maxlength="8000"
          /></label>
        </template>
      </template>
      <template v-else-if="step === 1">
        <slot />
        <label class="grid gap-1"
          >Zeitzone<Input v-model="run.time_zone" required placeholder="Europe/Berlin"
        /></label>
        <label class="grid gap-1"
          >Format<Select v-model="run.delivery_type" @change="overrideDelivery"
            ><option value="online">Online</option>
            <option value="onsite">Vor Ort</option></Select
          ></label
        >
        <label class="grid gap-1"
          >Veranstaltungsort<Input v-model="run.venue" maxlength="500" @input="overrideDelivery"
        /></label>
        <label class="grid gap-1"
          >Unterrichtssprache<Select v-model="run.teaching_language"
            ><option value="">Nicht festgelegt</option>
            <option value="de">Deutsch</option>
            <option value="en">Englisch</option></Select
          ></label
        >
        <label v-if="!academy" class="flex items-center gap-2"
          ><Checkbox v-model="run.exam_required" />Prüfung erforderlich</label
        >
        <CourseSessionFields v-model="slots" :time-zone="run.time_zone" />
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
        <Button v-if="step" variant="outline" @click="step--">Zurück</Button>
        <Button type="submit" :disabled="!validContent">{{ step === 2 ? 'Kurs anlegen' : 'Weiter' }}</Button>
        <Button variant="ghost" :disabled="saving" @click="emit('save')">Entwurf speichern</Button>
      </div>
    </fieldset>
    <p role="status" class="text-muted-foreground">{{ status }}</p>
  </form>
</template>
