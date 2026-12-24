<script setup lang="ts">
import { ref, watch } from 'vue'
import { templateName, type CourseTemplate } from '~/lib/template-library'

const props = defineProps<{
  target?: CourseTemplate
  duplicating: boolean
}>()

const emit = defineEmits<{
  close: []
  submit: [title: string]
}>()

const duplicateTitle = ref('')
const duplicateError = ref('')

watch(
  () => props.target,
  (row) => {
    if (row) {
      duplicateTitle.value = `${templateName(row)} (Kopie)`.slice(0, 200)
      duplicateError.value = ''
    }
  },
  { immediate: true },
)

function onSubmit() {
  const title = duplicateTitle.value.trim()
  if (!props.target || props.duplicating) return
  if (!title || title.length > 200) {
    duplicateError.value = 'Bitte einen gültigen Titel (1–200 Zeichen) eingeben.'
    return
  }
  duplicateError.value = ''
  emit('submit', title)
}
</script>

<template>
  <UModal
    :open="!!target"
    :dismissible="!duplicating"
    :close="!duplicating"
    title="Vorlage duplizieren"
    :description="target ? templateName(target) : undefined"
    @update:open="!$event && !duplicating && emit('close')"
  >
    <template #body>
      <form class="grid gap-3 text-sm" @submit.prevent="onSubmit">
        <label class="grid gap-1.5 font-medium">
          Titel der neuen Vorlage
          <UInput
            :model-value="duplicateTitle"
            maxlength="200"
            required
            :disabled="duplicating"
            class="w-full"
            @update:model-value="duplicateTitle = String($event ?? '')"
          />
        </label>
        <UAlert v-if="duplicateError" color="error" variant="subtle" role="alert" :title="duplicateError" />
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            :disabled="duplicating"
            @click="emit('close')"
          >
            Abbrechen
          </UButton>
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            :disabled="duplicating || !duplicateTitle.trim()"
          >
            {{ duplicating ? 'Wird dupliziert …' : 'Duplizieren' }}
          </UButton>
        </div>
      </form>
    </template>
  </UModal>
</template>
