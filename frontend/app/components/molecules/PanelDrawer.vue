<script setup lang="ts">
import Sheet from '~/components/ui/Sheet.vue'

withDefaults(
  defineProps<{
    open?: boolean
    title: string
    description?: string
    side?: 'left' | 'right'
  }>(),
  { open: false, side: 'right' },
)
const emit = defineEmits<{ 'update:open': [value: boolean] }>()
</script>

<template>
  <Sheet
    :open="open"
    :title="title"
    :description="description"
    :side="side"
    @update:open="emit('update:open', $event)"
  >
    <template v-if="$slots.icon" #icon><slot name="icon" /></template>
    <slot />
    <template v-if="$slots.footer" #footer><slot name="footer" /></template>
  </Sheet>
</template>
