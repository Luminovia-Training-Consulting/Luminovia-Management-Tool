<script setup lang="ts">
import { computed, ref } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { financeCurrencies } from '~/lib/finance'
import { expenseNames, expenseStates, type ExpenseFilters } from '~/lib/finance-expenses'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

type ExpenseGroup = {
  id: 'p_assignment' | 'p_customer' | 'p_lecturer' | 'p_course'
  name: string
  values: (readonly [string, string])[]
}

const form = defineModel<ExpenseFilters>({ required: true })

const props = defineProps<{
  groups: readonly ExpenseGroup[]
  valid: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  apply: []
  reset: [unit: 'month' | 'last_month' | 'quarter' | 'year']
}>()

const preset = ref<'month' | 'last_month' | 'quarter' | 'year' | ''>('year')
const hasActiveGroupFilter = computed(() => props.groups.some((group) => Boolean(form.value[group.id])))

const presetItems: PortalSelectItem[] = [
  selectItem('Benutzerdefiniert', ''),
  selectItem('Dieser Monat', 'month'),
  selectItem('Letzter Monat', 'last_month'),
  selectItem('Quartal', 'quarter'),
  selectItem('Jahr', 'year'),
]

const stateItems: PortalSelectItem[] = [
  selectItem('Alle', ''),
  ...expenseStates.map((item) => selectItem(expenseNames[item], item)),
]

const currencyItems: PortalSelectItem[] = [
  selectItem('Alle', ''),
  ...financeCurrencies.map((item) => selectItem(item, item)),
]

function groupItems(group: ExpenseGroup): PortalSelectItem[] {
  const current = form.value[group.id]
  const items: PortalSelectItem[] = [selectItem('Alle', '')]
  if (current && !group.values.some(([id]) => id === current)) {
    items.push(selectItem('Ausgewählter Eintrag', current))
  }
  for (const [id, label] of group.values) {
    items.push(selectItem(label, id))
  }
  return items
}

function onPresetChange(raw: unknown) {
  const value = fromSelectValue(raw)
  if (value === 'month' || value === 'last_month' || value === 'quarter' || value === 'year') {
    preset.value = value
    emit('reset', value)
  } else {
    preset.value = ''
  }
}
</script>

<template>
  <form class="space-y-2.5" @submit.prevent="emit('apply')">
    <fieldset class="grid gap-2.5 text-sm sm:grid-cols-2 lg:grid-cols-6 lg:items-end" :disabled="busy">
      <label class="grid gap-1 font-medium">
        Zeitraum
        <USelect
          :model-value="toSelectValue(preset)"
          :items="presetItems"
          value-key="value"
          label-key="label"
          aria-label="Zeitraum-Schnellauswahl"
          @update:model-value="onPresetChange"
        />
      </label>
      <label class="grid gap-1 font-medium">
        Von
        <UInput v-model="form.p_from" type="date" required @update:model-value="preset = ''" />
      </label>
      <label class="grid gap-1 font-medium">
        Bis
        <UInput v-model="form.p_through" type="date" required @update:model-value="preset = ''" />
      </label>
      <label class="grid gap-1 font-medium">
        Status
        <USelect
          :model-value="toSelectValue(form.p_state)"
          :items="stateItems"
          value-key="value"
          label-key="label"
          @update:model-value="form.p_state = fromSelectValue($event)"
        />
      </label>
      <label class="grid gap-1 font-medium">
        Währung
        <USelect
          :model-value="toSelectValue(form.p_currency)"
          :items="currencyItems"
          value-key="value"
          label-key="label"
          @update:model-value="form.p_currency = fromSelectValue($event)"
        />
      </label>
      <UButton type="submit" class="rounded-full" :disabled="busy || !valid">Auslagen filtern</UButton>
    </fieldset>
    <PortalDisclosure
      v-if="groups.length"
      :default-open="hasActiveGroupFilter"
      label="Weitere Filter (Auftrag, Kunde, Lehrkraft, Kurs)"
      trigger-class="text-xs font-medium text-muted-foreground"
    >
      <fieldset class="grid gap-2.5 pt-2 text-sm sm:grid-cols-2 lg:grid-cols-4" :disabled="busy">
        <label v-for="group in groups" :key="group.id" class="grid gap-1 font-medium">
          {{ group.name }}
          <USelect
            :model-value="toSelectValue(form[group.id])"
            :items="groupItems(group)"
            value-key="value"
            label-key="label"
            @update:model-value="form[group.id] = fromSelectValue($event)"
          />
        </label>
      </fieldset>
    </PortalDisclosure>
    <p v-if="!valid" role="alert" class="text-sm text-danger">
      Bitte einen Zeitraum mit höchstens 366 Tagen wählen.
    </p>
  </form>
</template>
