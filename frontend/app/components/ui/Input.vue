<script setup lang="ts">
import { computed, type HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const props = defineProps<{ class?: HTMLAttributes['class'] }>()
const model = defineModel<string>()
// Vue coerces numeric inputs, while editable fields also need a distinct empty state.
const field = computed({
  get: () => model.value ?? '',
  set: (value: string | number) => {
    model.value = String(value)
  },
})
</script>
<template>
  <input
    v-model="field"
    :class="
      cn(
        'min-h-11 w-full min-w-0 rounded-md border border-input bg-card px-3 text-base placeholder:text-muted-foreground disabled:opacity-50 md:text-sm',
        props.class,
      )
    "
  />
</template>
