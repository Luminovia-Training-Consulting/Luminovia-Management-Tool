<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import { financeCurrencies } from '~/lib/finance'
import { expenseNames, expenseStates, type ExpenseFilters } from '~/lib/finance-expenses'

const form = defineModel<ExpenseFilters>({ required: true })

defineProps<{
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
</script>

<template>
  <form class="space-y-2" @submit.prevent="emit('apply')">
    <div class="flex flex-wrap gap-2">
      <Button variant="outline" size="sm" :disabled="busy" @click="emit('reset', 'month')">Monat</Button>
      <Button variant="outline" size="sm" :disabled="busy" @click="emit('reset', 'last_month')"
        >Letzter Monat</Button
      >
      <Button variant="outline" size="sm" :disabled="busy" @click="emit('reset', 'quarter')">Quartal</Button>
      <Button variant="outline" size="sm" :disabled="busy" @click="emit('reset', 'year')">Jahr</Button>
    </div>
    <fieldset class="grid gap-2 text-sm sm:grid-cols-2 lg:grid-cols-4" :disabled="busy">
      <label>Von<Input v-model="form.p_from" type="date" required /></label>
      <label>Bis<Input v-model="form.p_through" type="date" required /></label>
      <label>
        Status
        <Select v-model="form.p_state">
          <option value="">Alle</option>
          <option v-for="item in expenseStates" :key="item" :value="item">
            {{ expenseNames[item] }}
          </option>
        </Select>
      </label>
      <label>
        Währung
        <Select v-model="form.p_currency">
          <option value="">Alle</option>
          <option v-for="item in financeCurrencies" :key="item">{{ item }}</option>
        </Select>
      </label>
      <label v-for="group in groups" :key="group.id">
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
    <p v-if="!valid" role="alert">Bitte einen Zeitraum mit höchstens 366 Tagen wählen.</p>
    <Button type="submit" :disabled="busy || !valid">Auslagen filtern</Button>
  </form>
</template>
