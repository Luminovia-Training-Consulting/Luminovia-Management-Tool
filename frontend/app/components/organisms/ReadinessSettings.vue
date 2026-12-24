<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { ref, watch } from 'vue'
import { changedTime, localTime } from '~/lib/course-clock'
import { meetingHref } from '~/lib/agenda-command'
import type { CourseReadiness, ReadinessChange } from '~/lib/course-readiness'
import Checkbox from '~/components/ui/Checkbox.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ course: CourseReadiness }>()
const emit = defineEmits<{ change: [action: ReadinessChange] }>()
let source = props.course.settings
const labels = {
  materials_required: 'Materialien',
  customer_required: 'Firma',
  contact_required: 'Ansprechperson',
  agreement_required: 'Vertrag',
  instructions_required: 'Hinweise',
}
const flags = ref({
  materials_required: source.materials_required,
  customer_required: source.customer_required,
  contact_required: source.contact_required,
  agreement_required: source.agreement_required,
  instructions_required: source.instructions_required,
})
const instructions = ref(source.instructions)
const link = ref(source.meeting_url)
const deadline = ref(localTime(source.preparation_deadline))
const title = ref('')
const user = ref('')
const required = ref(false)
const due = ref('')
const invalid = ref('')
// Re-sync the form whenever the course (or its saved settings) is replaced, e.g. after saving.
watch(
  () => props.course.settings,
  () => {
    source = props.course.settings
    flags.value = {
      materials_required: source.materials_required,
      customer_required: source.customer_required,
      contact_required: source.contact_required,
      agreement_required: source.agreement_required,
      instructions_required: source.instructions_required,
    }
    instructions.value = source.instructions
    link.value = source.meeting_url
    deadline.value = localTime(source.preparation_deadline)
    invalid.value = ''
  },
)
function settings() {
  invalid.value = ''
  if (link.value.trim() && !meetingHref(link.value.trim())) {
    invalid.value = 'Bitte einen gültigen HTTPS-Link ohne Zugangsdaten eingeben.'
    return
  }
  try {
    emit('change', {
      kind: 'settings',
      settings: {
        ...flags.value,
        instructions: instructions.value,
        meeting_url: link.value.trim(),
        preparation_deadline: changedTime(deadline.value, source.preparation_deadline),
      },
    })
  } catch {
    invalid.value = 'Bitte die Vorbereitungsfrist prüfen.'
  }
}
function assign() {
  invalid.value = ''
  try {
    const dueAt = changedTime(due.value, null)
    emit('change', {
      kind: 'assign',
      task: {
        title: title.value.trim(),
        responsible_user_id: user.value,
        required: required.value,
        archived: false,
        due_at: dueAt,
      },
    })
    title.value = ''
    user.value = ''
    required.value = false
    due.value = ''
  } catch {
    invalid.value = 'Bitte die Fälligkeit prüfen.'
  }
}
</script>
<template>
  <Disclosure trigger-class="font-semibold" label="Voraussetzungen bearbeiten">
    <form class="mt-3 grid min-w-0 gap-3" @submit.prevent="settings">
      <div class="grid sm:grid-cols-2">
        <Checkbox v-for="(label, key) in labels" :key="key" v-model="flags[key]"
          >{{ label }} erforderlich</Checkbox
        >
      </div>
      <label>Hinweise<Textarea rows="4" v-model="instructions" maxlength="20000" /></label>
      <label
        >Abweichender Meeting-Link<Input type="url" v-model="link" maxlength="2000" placeholder="https://"
      /></label>
      <label
        >Vorbereitungsfrist (Ortszeit dieses Geräts)<Input type="datetime-local" v-model="deadline"
      /></label>
      <Button type="submit">Voraussetzungen speichern</Button>
    </form>
  </Disclosure>
  <Disclosure v-if="course.responsible_people.length" trigger-class="font-semibold" label="Aufgabe zuweisen">
    <form class="mt-3 grid min-w-0 gap-3" @submit.prevent="assign">
      <div class="flex flex-wrap gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          @click="
            () => {
              title = 'Dozent hat Zugang (z. B. MS Teams / Firmenportal)'
              required = true
            }
          "
          >Vorlage: Dozent hat Zugang (Teams / Portal)</Button
        >
      </div>
      <label>Aufgabe<Input required v-model="title" maxlength="500" /></label>
      <label
        >Verantwortlich<Select v-model="user" required
          ><option value="">Bitte wählen</option>
          <option v-for="person in course.responsible_people" :key="person.id" :value="person.id">
            {{ person.display_name }}
          </option></Select
        ></label
      >
      <label>Fällig am (Ortszeit dieses Geräts)<Input type="datetime-local" v-model="due" /></label>
      <Checkbox v-model="required">Erforderlich</Checkbox
      ><Button type="submit" :disabled="!title.trim()">Aufgabe zuweisen</Button>
    </form>
  </Disclosure>
  <p v-if="invalid" role="alert" class="text-danger">{{ invalid }}</p>
</template>
