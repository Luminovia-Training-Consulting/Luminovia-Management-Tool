<script setup lang="ts">
import { computed, type HTMLAttributes } from 'vue'
import type { DropdownMenuItem } from '@nuxt/ui'
import { cn } from '~/lib/utils'

export type FinanceExportOption =
  | 'csv'
  | 'datev'
  | 'datev-skr04'
  | 'einvoice'
  | 'sepa'
  | 'dunning'
  | 'xlsx'
  | 'json'
  | 'summary-csv'
  | 'print'

const optionMeta: Record<FinanceExportOption, { label: string; icon: string }> = {
  csv: { label: 'Als CSV exportieren', icon: 'i-lucide-file-spreadsheet' },
  datev: { label: 'DATEV-Export (CSV)', icon: 'i-lucide-file-spreadsheet' },
  'datev-skr04': { label: 'DATEV-Export (SKR04)', icon: 'i-lucide-file-spreadsheet' },
  einvoice: { label: 'E-Rechnung (XRechnung / ZUGFeRD)', icon: 'i-lucide-file-code-2' },
  sepa: { label: 'SEPA-Sammelüberweisung (pain.001)', icon: 'i-lucide-landmark' },
  dunning: { label: 'Mahnwesen (PDF)', icon: 'i-lucide-bell-ring' },
  xlsx: { label: 'Als Excel (XLSX) exportieren', icon: 'i-lucide-file-spreadsheet' },
  json: { label: 'Als JSON exportieren', icon: 'i-lucide-file-json' },
  'summary-csv': { label: 'Zusammenfassung (CSV)', icon: 'i-lucide-file-text' },
  print: { label: 'Drucken', icon: 'i-lucide-printer' },
}

const documentEngineOptions = new Set<FinanceExportOption>(['einvoice', 'sepa', 'dunning'])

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

const variantMap: Record<
  NonNullable<typeof props.variant>,
  { color: 'primary' | 'neutral'; variant: 'solid' | 'soft' | 'ghost' | 'outline' }
> = {
  default: { color: 'primary', variant: 'solid' },
  secondary: { color: 'neutral', variant: 'soft' },
  ghost: { color: 'neutral', variant: 'ghost' },
  outline: { color: 'neutral', variant: 'outline' },
  tinted: { color: 'primary', variant: 'soft' },
}

const buttonStyle = computed(() => variantMap[props.variant])
const buttonSize = computed(() => (props.size === 'default' ? 'md' : props.size))

const menuItems = computed<DropdownMenuItem[][]>(() => {
  const groups: DropdownMenuItem[][] = []
  let current: DropdownMenuItem[] = []
  let inEngineGroup = false
  props.options.forEach((option, index) => {
    const isEngine = documentEngineOptions.has(option)
    if (
      index > 0 &&
      current.length &&
      (option === 'print' || (isEngine && !inEngineGroup) || (!isEngine && inEngineGroup))
    ) {
      groups.push(current)
      current = []
    }
    inEngineGroup = isEngine
    current.push({
      label: optionMeta[option].label,
      icon: optionMeta[option].icon,
      disabled: props.disabled || props.busy,
      onSelect: () => onSelect(option),
    })
  })
  if (current.length) groups.push(current)
  return groups
})

function onSelect(key: string) {
  if (props.disabled || props.busy) return
  if (props.options.includes(key as FinanceExportOption)) {
    emit('select', key as FinanceExportOption)
  }
}
</script>

<template>
  <UDropdownMenu :items="menuItems" :content="{ align: props.align, side: 'bottom', sideOffset: 6 }">
    <UButton
      type="button"
      :color="buttonStyle.color"
      :variant="buttonStyle.variant"
      :size="buttonSize"
      :loading="props.busy"
      :icon="props.busy ? undefined : 'i-lucide-download'"
      trailing-icon="i-lucide-chevron-down"
      :disabled="props.disabled || props.busy || !props.options.length"
      :aria-busy="props.busy || undefined"
      :class="cn('rounded-full', props.class)"
    >
      {{ props.label }}
    </UButton>
  </UDropdownMenu>
</template>
