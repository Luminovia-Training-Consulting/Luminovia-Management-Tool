<script setup lang="ts">
import { CheckboxRoot, CheckboxIndicator } from 'reka-ui'
import { Check } from 'lucide-vue-next'
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const props = defineProps<{
  disabled?: boolean
  class?: HTMLAttributes['class']
}>()
const checked = defineModel<boolean>({ default: false })
</script>
<template>
  <CheckboxRoot
    :model-value="checked"
    :disabled="disabled"
    :class="
      cn(
        'group inline-flex min-h-11 cursor-pointer items-center gap-2 text-left text-sm disabled:cursor-not-allowed disabled:opacity-50',
        props.class,
      )
    "
    @update:model-value="checked = $event === true"
  >
    <span
      :class="
        cn(
          'flex size-5 shrink-0 items-center justify-center rounded-md border border-input transition-colors duration-150 group-hover:border-primary/70',
          checked && 'border-primary bg-primary text-primary-foreground shadow-2xs',
        )
      "
    >
      <CheckboxIndicator><Check class="size-4" aria-hidden="true" /></CheckboxIndicator>
    </span>
    <span><slot /></span>
  </CheckboxRoot>
</template>
