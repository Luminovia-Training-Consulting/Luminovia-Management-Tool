<script setup lang="ts">
import { Search } from 'lucide-vue-next'
import type { HTMLAttributes } from 'vue'
import Input from '~/components/ui/Input.vue'
import { cn } from '~/lib/utils'
defineOptions({ inheritAttrs: false })
const props = defineProps<{ label: string; class?: HTMLAttributes['class'] }>()
const model = defineModel<string>({ required: true })
</script>
<template>
  <div :class="cn('relative min-w-0', props.class)">
    <Search
      aria-hidden="true"
      class="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
    />
    <Input v-model="model" type="search" class="ps-10" :aria-label="label" v-bind="$attrs" />
  </div>
</template>
