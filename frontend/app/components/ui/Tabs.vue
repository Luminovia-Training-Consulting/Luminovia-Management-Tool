<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from 'reka-ui'
import { cn } from '~/lib/utils'

export interface TabItem {
  value: string
  label: string
  disabled?: boolean
}

const props = withDefaults(
  defineProps<{
    items: readonly TabItem[]
    defaultValue?: string
    label?: string
    activationMode?: 'automatic' | 'manual'
    class?: HTMLAttributes['class']
    listClass?: HTMLAttributes['class']
    triggerClass?: HTMLAttributes['class']
    contentClass?: HTMLAttributes['class']
  }>(),
  {},
)
const model = defineModel<string>()
</script>

<template>
  <TabsRoot
    v-model="model"
    :default-value="props.defaultValue ?? props.items[0]?.value"
    :activation-mode="props.activationMode"
    :class="cn('grid min-w-0 gap-3', props.class)"
  >
    <TabsList
      :aria-label="props.label"
      :class="
        cn(
          'inline-flex max-w-full flex-wrap items-center gap-1 rounded-xl border border-hairline bg-surface-muted/80 p-1',
          props.listClass,
        )
      "
    >
      <TabsTrigger
        v-for="item in props.items"
        :key="item.value"
        :value="item.value"
        :disabled="item.disabled"
        :class="
          cn(
            'inline-flex min-h-9 cursor-pointer items-center justify-center rounded-lg px-3 py-1.5 text-sm font-medium text-muted-foreground transition-colors duration-150 hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring data-[state=active]:bg-card data-[state=active]:text-foreground data-[state=active]:shadow-xs data-[state=active]:ring-1 data-[state=active]:ring-hairline/80 disabled:pointer-events-none disabled:opacity-50',
            props.triggerClass,
          )
        "
      >
        {{ item.label }}
      </TabsTrigger>
    </TabsList>
    <TabsContent
      v-for="item in props.items"
      :key="item.value"
      :value="item.value"
      :class="
        cn(
          'min-w-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
          props.contentClass,
        )
      "
    >
      <slot :name="item.value" />
    </TabsContent>
  </TabsRoot>
</template>
