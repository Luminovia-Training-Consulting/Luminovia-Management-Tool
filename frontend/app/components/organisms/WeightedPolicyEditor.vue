<script setup lang="ts">
import { computed, ref, toRaw, watch } from 'vue'
import {
  weightedSourceLabel,
  weightedTreatmentLabels,
  type WeightedPolicy,
  type WeightedSource,
  type WeightedTreatment,
} from '~/lib/course-gradebook-weighted'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{
  policy: WeightedPolicy | null
  sources: WeightedSource[]
  busy: boolean
}>()

const emit = defineEmits<{
  save: [
    payload: {
      threshold: number
      missing_required: 'block' | 'zero'
      separate_reviewer: boolean
      categories: Array<{ id: string; parent_id: string | null; label: string }>
      items: Array<{ key: string; weight: number; treatment: WeightedTreatment; category_id: string | null }>
    },
  ]
}>()

type DraftItem = { key: string; weight: number; treatment: WeightedTreatment; category_id: string | null }

const rowKeys = new WeakMap<object, number>()
let nextRowKey = 1
function rowKey(item: object): number {
  const raw = toRaw(item)
  let key = rowKeys.get(raw)
  if (key === undefined) {
    key = nextRowKey++
    rowKeys.set(raw, key)
  }
  return key
}

const threshold = ref('50')
const missingRequired = ref<'block' | 'zero'>('block')
const separateReviewer = ref(false)
const items = ref<DraftItem[]>([])

watch(
  () => [props.policy, props.sources] as const,
  ([current, sourceList]) => {
    threshold.value = String(current?.threshold ?? 50)
    missingRequired.value = current?.missing_required ?? 'block'
    separateReviewer.value = current?.separate_reviewer ?? false
    if (current?.items.length) {
      items.value = current.items.map((item) => ({
        key: item.key,
        weight: item.weight,
        treatment: item.treatment,
        category_id: item.category_id,
      }))
    } else if (sourceList.length) {
      items.value = [{ key: sourceList[0]!.key, weight: 100, treatment: 'required', category_id: null }]
    }
  },
  { immediate: true },
)

const sourceOptions = computed<PortalSelectItem[]>(() =>
  props.sources.map((source) => selectItem(weightedSourceLabel(source), source.key)),
)
const missingOptions: PortalSelectItem[] = [
  selectItem('Freigabe blockieren', 'block'),
  selectItem('Mit 0 % bewerten', 'zero'),
]
const treatmentOptions: PortalSelectItem[] = [
  selectItem(weightedTreatmentLabels.required, 'required'),
  selectItem(weightedTreatmentLabels.optional, 'optional'),
  selectItem(weightedTreatmentLabels.bonus, 'bonus'),
]

const baseWeightSum = computed(() =>
  items.value.filter((item) => item.treatment !== 'bonus').reduce((sum, item) => sum + item.weight, 0),
)
const bonusWeightSum = computed(() =>
  items.value.filter((item) => item.treatment === 'bonus').reduce((sum, item) => sum + item.weight, 0),
)
const canSave = computed(() => {
  const pct = Number(threshold.value)
  const keys = items.value.map((item) => item.key)
  return (
    Number.isInteger(pct) &&
    pct >= 0 &&
    pct <= 100 &&
    items.value.length > 0 &&
    items.value.length <= 30 &&
    new Set(keys).size === keys.length &&
    items.value.every((item) => Number.isInteger(item.weight) && item.weight >= 1 && item.weight <= 100) &&
    baseWeightSum.value === 100 &&
    bonusWeightSum.value <= 100
  )
})

function addItem() {
  const unused = props.sources.find((s) => !items.value.some((i) => i.key === s.key))
  if (!unused || items.value.length >= 30) return
  items.value.push({ key: unused.key, weight: 10, treatment: 'optional', category_id: null })
}

function submit() {
  if (!canSave.value) return
  emit('save', {
    threshold: Number(threshold.value),
    missing_required: missingRequired.value,
    separate_reviewer: separateReviewer.value,
    categories: props.policy?.categories ?? [],
    items: items.value.map((item) => ({ ...item })),
  })
}
</script>
<template>
  <div class="grid gap-3 rounded-xl border border-default bg-elevated p-3">
    <div class="grid gap-3 sm:grid-cols-2">
      <UFormField label="Bestehensgrenze (%)">
        <UInput v-model="threshold" type="number" min="0" max="100" class="w-full" :disabled="busy" />
      </UFormField>
      <UFormField label="Fehlende Pflichtleistungen">
        <USelect
          :model-value="missingRequired"
          :items="missingOptions"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="missingRequired = (fromSelectValue($event) || 'block') as 'block' | 'zero'"
        />
      </UFormField>
    </div>
    <USwitch v-model="separateReviewer" label="Vier-Augen-Prinzip bei Freigabe" :disabled="busy" />
    <div class="grid gap-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-xs font-medium">
          Gewichtung (Basis: <span class="tabular-nums">{{ baseWeightSum }}</span> / 100 %, Bonus:
          <span class="tabular-nums">{{ bonusWeightSum }}</span> / 100 %)
        </span>
        <UButton
          size="xs"
          color="neutral"
          variant="outline"
          icon="i-lucide-plus"
          :disabled="busy || items.length >= sources.length || items.length >= 30"
          @click="addItem"
        >
          Position ergänzen
        </UButton>
      </div>
      <div
        v-for="(item, idx) in items"
        :key="rowKey(item)"
        class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_6rem_8rem_auto] sm:items-end"
      >
        <UFormField label="Quelle">
          <USelect
            :model-value="item.key"
            :items="sourceOptions"
            value-key="value"
            label-key="label"
            class="w-full"
            :disabled="busy"
            @update:model-value="item.key = fromSelectValue($event)"
          />
        </UFormField>
        <UFormField label="Gewicht (%)">
          <UInput
            :model-value="String(item.weight)"
            type="number"
            min="1"
            max="100"
            class="w-full"
            :disabled="busy"
            @update:model-value="item.weight = Number($event ?? 0)"
          />
        </UFormField>
        <UFormField label="Art">
          <USelect
            :model-value="item.treatment"
            :items="treatmentOptions"
            value-key="value"
            label-key="label"
            class="w-full"
            :disabled="busy"
            @update:model-value="
              item.treatment = (fromSelectValue($event) || 'required') as WeightedTreatment
            "
          />
        </UFormField>
        <UButton
          size="xs"
          color="error"
          variant="ghost"
          icon="i-lucide-trash-2"
          aria-label="Position entfernen"
          :disabled="busy || items.length <= 1"
          @click="items.splice(idx, 1)"
        />
      </div>
    </div>
    <div class="flex justify-end">
      <UButton color="primary" variant="solid" :loading="busy" :disabled="!canSave" @click="submit">
        Richtlinie speichern
      </UButton>
    </div>
  </div>
</template>
