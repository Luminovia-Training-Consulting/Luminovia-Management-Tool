<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
defineOptions({ inheritAttrs: false })
const props = defineProps<{ label: string; class?: HTMLAttributes['class'] }>()
const model = defineModel<string>({ required: true })
</script>
<template>
  <UInput
    v-model="model"
    type="search"
    icon="i-lucide-search"
    :aria-label="label"
    :class="cn('w-full min-w-0', props.class)"
    v-bind="$attrs"
  />
</template>
