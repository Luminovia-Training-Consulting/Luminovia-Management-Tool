<script setup lang="ts">
import { computed, type Component, type HTMLAttributes } from 'vue'
import {
  ChevronDown,
  Download,
  FileJson,
  FileSpreadsheet,
  FileText,
  LoaderCircle,
  Printer,
} from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'

export type FinanceExportOption = 'csv' | 'datev' | 'xlsx' | 'json' | 'summary-csv' | 'print'

const optionMeta: Record<FinanceExportOption, { label: string; icon: Component }> = {
  csv: { label: 'Als CSV exportieren', icon: FileSpreadsheet },
  datev: { label: 'DATEV-Export (CSV)', icon: FileSpreadsheet },
  xlsx: { label: 'Als Excel (XLSX) exportieren', icon: FileSpreadsheet },
  json: { label: 'Als JSON exportieren', icon: FileJson },
  'summary-csv': { label: 'Zusammenfassung (CSV)', icon: FileText },
  print: { label: 'Drucken', icon: Printer },
}

const props = withDefaults(
  defineProps<{
    options?: readonly FinanceExportOption[]
    disabled?: boolean
    busy?: boolean
    label?: string
    align?: 'start' | 'center' | 'end'
    variant?: 'default' | 'secondary' | 'ghost' | 'outline' | 'tinted'
    size?: 'default' | 'sm' | 'lg'
    class?: HTMLAttributes['class']
  }>(),
  {
    options: () => ['csv', 'json', 'print'],
    disabled: false,
    busy: false,
    label: 'Exportieren',
    align: 'end',
    variant: 'outline',
    size: 'sm',
  },
)

const emit = defineEmits<{
  select: [format: FinanceExportOption]
}>()

const menuItems = computed<MenuActionItem[]>(() =>
  props.options.map((option, index) => ({
    key: option,
    label: optionMeta[option].label,
    icon: optionMeta[option].icon,
    disabled: props.disabled || props.busy,
    separatorBefore: option === 'print' && index > 0,
  })),
)

function onSelect(key: string) {
  if (props.disabled || props.busy) return
  if (props.options.includes(key as FinanceExportOption)) {
    emit('select', key as FinanceExportOption)
  }
}
</script>

<template>
  <DropdownMenu :items="menuItems" :align="props.align" @select="onSelect">
    <template #trigger>
      <Button
        type="button"
        :variant="props.variant"
        :size="props.size"
        shape="pill"
        :disabled="props.disabled || props.busy || !props.options.length"
        :aria-busy="props.busy || undefined"
        :class="props.class"
      >
        <LoaderCircle v-if="props.busy" class="motion-safe:animate-spin" aria-hidden="true" />
        <Download v-else aria-hidden="true" />
        <span>{{ props.label }}</span>
        <ChevronDown aria-hidden="true" />
      </Button>
    </template>
  </DropdownMenu>
</template>
