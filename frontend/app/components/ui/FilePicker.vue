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
    class="block min-h-11 w-full min-w-0 cursor-pointer rounded-lg border border-dashed border-input bg-surface-muted/40 px-2.5 py-1.5 text-sm text-muted-foreground transition-colors hover:border-primary/50 hover:bg-surface-muted file:mr-3 file:cursor-pointer file:rounded-md file:border file:border-hairline file:bg-card file:px-3 file:py-1.5 file:text-xs file:font-medium file:text-foreground file:shadow-2xs hover:file:bg-accent disabled:cursor-not-allowed disabled:opacity-50"
    @change="select"
  />
</template>
