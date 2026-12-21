<script setup lang="ts">
import { ref } from 'vue'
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
const source = props.course.settings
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
    emit('change', {
      kind: 'assign',
      task: {
        title: title.value.trim(),
        responsible_user_id: user.value,
        required: required.value,
        archived: false,
        due_at: changedTime(due.value, null),
      },
    })
  } catch {
    invalid.value = 'Bitte die Fälligkeit prüfen.'
  }
}
</script>
<template>
  <details class="border-t pt-3">
    <summary class="cursor-pointer font-semibold">Voraussetzungen bearbeiten</summary>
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
  </details>
  <details v-if="course.responsible_people.length" class="border-t pt-3">
    <summary class="cursor-pointer font-semibold">Aufgabe zuweisen</summary>
    <form class="mt-3 grid min-w-0 gap-3" @submit.prevent="assign">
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
  </details>
  <p v-if="invalid" role="alert" class="text-danger">{{ invalid }}</p>
</template>
