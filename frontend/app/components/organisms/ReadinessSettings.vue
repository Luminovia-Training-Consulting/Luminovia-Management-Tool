<script setup lang="ts">
import { ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { changedTime, localTime } from '~/lib/course-clock'
import type { CourseReadiness, ReadinessChange } from '~/lib/course-readiness'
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
  <PortalDisclosure trigger-class="font-semibold" label="Voraussetzungen bearbeiten">
    <form class="mt-3 grid min-w-0 gap-3" @submit.prevent="settings">
      <div class="grid gap-2 sm:grid-cols-2">
        <UCheckbox
          v-for="(label, key) in labels"
          :key="key"
          :model-value="flags[key]"
          :label="`${label} erforderlich`"
          :disabled="disabled"
          @update:model-value="flags[key] = $event === true"
        />
      </div>
      <label class="grid gap-1 text-sm font-medium"
        >Hinweise<UTextarea
          :model-value="instructions"
          :rows="4"
          :maxlength="20000"
          :disabled="disabled"
          class="w-full"
          @update:model-value="instructions = String($event ?? '')"
      /></label>
      <label class="grid gap-1 text-sm font-medium"
        >Vorbereitungsfrist (Ortszeit dieses Geräts)<UInput
          :model-value="deadline"
          type="datetime-local"
          :disabled="disabled"
          class="w-full"
          @update:model-value="deadline = String($event ?? '')"
      /></label>
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        class="justify-self-start rounded-full"
        :disabled="disabled"
        >Voraussetzungen speichern</UButton
      >
      <p v-if="invalid" role="alert" class="text-sm text-danger">{{ invalid }}</p>
    </form>
  </PortalDisclosure>
</template>
