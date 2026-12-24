<script setup lang="ts">
import { nextTick, ref } from 'vue'

const props = defineProps<{
  label: string
  accept: string
  disabled?: boolean
  multiple?: boolean
}>()

const emit = defineEmits<{
  select: [file: File]
  files: [files: File[]]
}>()

const model = ref<File | File[] | null>(null)

function onUpdate(value: File | File[] | null | undefined) {
  if (!value) return
  if (props.multiple) {
    const selected = Array.isArray(value) ? value : [value]
    if (selected.length) emit('files', selected)
  } else {
    const first = Array.isArray(value) ? value[0] : value
    if (first instanceof File) emit('select', first)
  }
  void nextTick(() => {
    model.value = null
  })
}
</script>

<template>
  <UFileUpload
    v-model="model"
    :aria-label="props.label"
    :label="props.label"
    :accept="props.accept"
    :multiple="props.multiple"
    :disabled="props.disabled"
    :preview="false"
    :reset="true"
    size="sm"
    class="w-full"
    @update:model-value="onUpdate"
  />
</template>
