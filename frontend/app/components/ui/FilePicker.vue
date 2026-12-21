<script setup lang="ts">
const props = defineProps<{
  label: string
  accept: string
  disabled?: boolean
  multiple?: boolean
}>()
const emit = defineEmits<{ select: [file: File]; files: [files: File[]] }>()
function select(event: Event) {
  const input = event.target as HTMLInputElement
  const files = Array.from(input.files ?? [])
  input.value = ''
  if (!files.length) return
  if (props.multiple) emit('files', files)
  else if (files[0]) emit('select', files[0])
}
</script>
<template>
  <input
    type="file"
    :aria-label="label"
    :accept="accept"
    :multiple="multiple"
    :disabled="disabled"
    class="block min-h-11 w-full min-w-0 cursor-pointer rounded-md border border-input p-1 text-sm text-muted-foreground file:mr-2 file:cursor-pointer file:rounded file:bg-secondary file:px-3 file:py-2 file:text-secondary-foreground disabled:opacity-50"
    @change="select"
  />
</template>
