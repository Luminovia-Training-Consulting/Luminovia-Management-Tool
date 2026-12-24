<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { ref, watch } from 'vue'
import { changedTime, localTime } from '~/lib/course-clock'
import type { CourseReadiness, ReadinessChange } from '~/lib/course-readiness'
import Checkbox from '~/components/ui/Checkbox.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Input from '~/components/ui/Input.vue'
const props = defineProps<{ course: CourseReadiness; disabled?: boolean }>()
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
const deadline = ref(localTime(source.preparation_deadline))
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
    deadline.value = localTime(source.preparation_deadline)
    invalid.value = ''
  },
)
function settings() {
  invalid.value = ''
  try {
    emit('change', {
      kind: 'settings',
      settings: {
        ...flags.value,
        instructions: instructions.value,
        meeting_url: source.meeting_url,
        preparation_deadline: changedTime(deadline.value, source.preparation_deadline),
      },
    })
  } catch {
    invalid.value = 'Bitte die Vorbereitungsfrist prüfen.'
  }
}
</script>
<template>
  <Disclosure trigger-class="font-semibold" label="Voraussetzungen bearbeiten">
    <form class="mt-3 grid min-w-0 gap-3" @submit.prevent="settings">
      <div class="grid gap-2 sm:grid-cols-2">
        <Checkbox v-for="(label, key) in labels" :key="key" v-model="flags[key]" :disabled="disabled"
          >{{ label }} erforderlich</Checkbox
        >
      </div>
      <label class="grid gap-1 text-sm font-medium"
        >Hinweise<Textarea v-model="instructions" rows="4" maxlength="20000" :disabled="disabled"
      /></label>
      <label class="grid gap-1 text-sm font-medium"
        >Vorbereitungsfrist (Ortszeit dieses Geräts)<Input
          v-model="deadline"
          type="datetime-local"
          :disabled="disabled"
      /></label>
      <Button type="submit" shape="pill" class="justify-self-start" :disabled="disabled"
        >Voraussetzungen speichern</Button
      >
      <p v-if="invalid" role="alert" class="text-sm text-danger">{{ invalid }}</p>
    </form>
  </Disclosure>
</template>
