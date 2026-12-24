<script setup lang="ts">
import { computed } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import type { CourseReadiness } from '~/lib/course-readiness'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

const props = defineProps<{
  responsiblePeople: CourseReadiness['responsible_people']
  assignTitle: string
  assignUser: string
  assignDue: string
  assignRequired: boolean
  assignError: string
  busy: boolean
  hasWarning: boolean
}>()

const emit = defineEmits<{
  'update:assignTitle': [value: string]
  'update:assignUser': [value: string]
  'update:assignDue': [value: string]
  'update:assignRequired': [value: boolean]
  submit: []
}>()

const assignUserItems = computed(() => [
  selectItem('Bitte wählen', ''),
  ...props.responsiblePeople.map((person) => selectItem(person.display_name, person.id)),
])

function applyAccessTaskTemplate() {
  emit('update:assignTitle', 'Dozent hat Zugang (z. B. MS Teams / Firmenportal)')
  emit('update:assignRequired', true)
}
</script>

<template>
  <PortalDisclosure trigger-class="font-semibold" label="Aufgabe zuweisen">
    <form class="mt-1 grid min-w-0 gap-3" @submit.prevent="emit('submit')">
      <div class="flex flex-wrap gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="min-h-9 rounded-full"
          :disabled="busy || hasWarning"
          @click="applyAccessTaskTemplate"
        >
          Vorlage: Dozent hat Zugang (Teams / Portal)
        </UButton>
      </div>
      <label class="grid gap-1 text-sm font-medium">
        Aufgabe
        <UInput
          :model-value="assignTitle"
          required
          :maxlength="500"
          :disabled="busy || hasWarning"
          class="w-full"
          @update:model-value="emit('update:assignTitle', String($event ?? ''))"
        />
      </label>
      <label class="grid gap-1 text-sm font-medium">
        Verantwortlich
        <USelect
          :model-value="toSelectValue(assignUser)"
          :items="assignUserItems"
          value-key="value"
          label-key="label"
          :disabled="busy || hasWarning"
          class="w-full"
          @update:model-value="emit('update:assignUser', fromSelectValue($event))"
        />
      </label>
      <label class="grid gap-1 text-sm font-medium">
        Fällig am (Ortszeit dieses Geräts)
        <UInput
          :model-value="assignDue"
          type="datetime-local"
          :disabled="busy || hasWarning"
          class="w-full"
          @update:model-value="emit('update:assignDue', String($event ?? ''))"
        />
      </label>
      <UCheckbox
        :model-value="assignRequired"
        :disabled="busy || hasWarning"
        label="Erforderlich"
        @update:model-value="emit('update:assignRequired', $event === true)"
      />
      <UAlert v-if="assignError" color="error" variant="subtle" role="alert" :description="assignError" />
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        class="justify-self-start rounded-full"
        :disabled="busy || hasWarning || !assignTitle.trim()"
      >
        Aufgabe zuweisen
      </UButton>
    </form>
  </PortalDisclosure>
</template>
