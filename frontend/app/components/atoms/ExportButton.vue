<script setup lang="ts">
import type { Component, HTMLAttributes } from 'vue'
import { computed } from 'vue'
import {
  Calendar,
  Download,
  FileJson,
  FileSpreadsheet,
  FileText,
  LoaderCircle,
  Printer,
} from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'

export type ExportFormat = 'csv' | 'json' | 'pdf' | 'xlsx' | 'ics' | 'print'

const icons: Record<ExportFormat, Component> = {
  csv: FileSpreadsheet,
  json: FileJson,
  pdf: FileText,
  xlsx: FileSpreadsheet,
  ics: Calendar,
  print: Printer,
}

const props = withDefaults(
  defineProps<{
    format?: ExportFormat
    variant?:
      | 'default'
      | 'secondary'
      | 'ghost'
      | 'outline'
      | 'destructive'
      | 'link'
      | 'tinted'
      | 'accent'
      | 'brand'
    size?: 'default' | 'sm' | 'icon' | 'lg'
    shape?: 'default' | 'pill' | 'square'
    disabled?: boolean
    loading?: boolean
    class?: HTMLAttributes['class']
  }>(),
  {
    variant: 'outline',
    size: 'sm',
    shape: 'pill',
    disabled: false,
    loading: false,
  },
)

const icon = computed(() => (props.format ? icons[props.format] : Download))
</script>

<template>
  <Button
    :variant="props.variant"
    :size="props.size"
    :shape="props.shape"
    :disabled="props.disabled || props.loading"
    :aria-busy="props.loading || undefined"
    :class="props.class"
  >
    <LoaderCircle v-if="props.loading" aria-hidden="true" class="motion-safe:animate-spin" />
    <component :is="icon" v-else aria-hidden="true" />
    <slot />
  </Button>
</template>
