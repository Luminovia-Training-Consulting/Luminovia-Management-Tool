<script setup lang="ts">
import { computed, ref } from 'vue'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import { financeCurrencies } from '~/lib/finance'
import { expenseNames, expenseStates, type ExpenseFilters } from '~/lib/finance-expenses'

const form = defineModel<ExpenseFilters>({ required: true })

const props = defineProps<{
  groups: readonly {
    id: 'p_assignment' | 'p_customer' | 'p_lecturer' | 'p_course'
    name: string
    values: (readonly [string, string])[]
  }[]
  valid: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  apply: []
  reset: [unit: 'month' | 'last_month' | 'quarter' | 'year']
}>()

const preset = ref<'month' | 'last_month' | 'quarter' | 'year' | ''>('year')
const hasActiveGroupFilter = computed(() => props.groups.some((group) => Boolean(form.value[group.id])))

function onPresetChange(value: string | undefined) {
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
        <Select
          :model-value="preset"
          aria-label="Zeitraum-Schnellauswahl"
          @update:model-value="onPresetChange"
        >
          <option value="">Benutzerdefiniert</option>
          <option value="month">Dieser Monat</option>
          <option value="last_month">Letzter Monat</option>
          <option value="quarter">Quartal</option>
          <option value="year">Jahr</option>
        </Select>
      </label>
      <label class="grid gap-1 font-medium">
        Von
        <Input v-model="form.p_from" type="date" required @update:model-value="preset = ''" />
      </label>
      <label class="grid gap-1 font-medium">
        Bis
        <Input v-model="form.p_through" type="date" required @update:model-value="preset = ''" />
      </label>
      <label class="grid gap-1 font-medium">
        Status
        <Select v-model="form.p_state">
          <option value="">Alle</option>
          <option v-for="item in expenseStates" :key="item" :value="item">
            {{ expenseNames[item] }}
          </option>
        </Select>
      </label>
      <label class="grid gap-1 font-medium">
        Währung
        <Select v-model="form.p_currency">
          <option value="">Alle</option>
          <option v-for="item in financeCurrencies" :key="item">{{ item }}</option>
        </Select>
      </label>
      <Button type="submit" shape="pill" :disabled="busy || !valid">Auslagen filtern</Button>
    </fieldset>
    <Disclosure
      v-if="groups.length"
      :default-open="hasActiveGroupFilter"
      label="Weitere Filter (Auftrag, Kunde, Lehrkraft, Kurs)"
      trigger-class="text-xs font-medium text-muted-foreground"
    >
      <fieldset class="grid gap-2.5 pt-2 text-sm sm:grid-cols-2 lg:grid-cols-4" :disabled="busy">
        <label v-for="group in groups" :key="group.id" class="grid gap-1 font-medium">
          {{ group.name }}
          <Select v-model="form[group.id]">
            <option value="">Alle</option>
            <option
              v-if="form[group.id] && !group.values.some(([id]) => id === form[group.id])"
              :value="form[group.id]"
            >
              Ausgewählter Eintrag
            </option>
            <option v-for="[id, label] in group.values" :key="id" :value="id">{{ label }}</option>
          </Select>
        </label>
      </fieldset>
    </Disclosure>
    <p v-if="!valid" role="alert" class="text-sm text-danger">
      Bitte einen Zeitraum mit höchstens 366 Tagen wählen.
    </p>
  </form>
</template>
