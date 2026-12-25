<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { validZone } from '../../../shared/courses/dates'
import { instant, localMinute } from '~/lib/agenda-command'
import type { CourseReadiness, ReadinessChange } from '~/lib/course-readiness'
const props = defineProps<{ course: CourseReadiness; disabled?: boolean }>()
const emit = defineEmits<{ change: [action: ReadinessChange] }>()
const courseZone = computed(() =>
  props.course.time_zone && validZone(props.course.time_zone) ? props.course.time_zone : 'UTC',
)
function formatInCourseZone(iso: string | null, zone: string): string {
  return iso ? localMinute(new Date(iso), zone) : ''
}
function resolveDeadline(value: string, original: string | null, zone: string): string | null {
  if (value === formatInCourseZone(original, zone)) return original
  return value ? instant(value, zone) : null
}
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
const deadline = ref(formatInCourseZone(source.preparation_deadline, courseZone.value))
const invalid = ref('')
// Re-sync the form whenever the course (or its saved settings/time zone) is replaced, e.g. after saving.
watch([() => props.course.settings, courseZone], () => {
  source = props.course.settings
  flags.value = {
    materials_required: source.materials_required,
    customer_required: source.customer_required,
    contact_required: source.contact_required,
    agreement_required: source.agreement_required,
    instructions_required: source.instructions_required,
  }
  instructions.value = source.instructions
  deadline.value = formatInCourseZone(source.preparation_deadline, courseZone.value)
  invalid.value = ''
})
function settings() {
  invalid.value = ''
  try {
    emit('change', {
      kind: 'settings',
      settings: {
        ...flags.value,
        instructions: instructions.value,
        meeting_url: source.meeting_url,
        preparation_deadline: resolveDeadline(deadline.value, source.preparation_deadline, courseZone.value),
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
        >Vorbereitungsfrist (Ortszeit · {{ courseZone }})<UInput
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
