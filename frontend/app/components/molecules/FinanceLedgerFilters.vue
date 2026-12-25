<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { financeCurrencies, financeStatuses } from '~/lib/finance'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

defineProps<{
  linked: boolean
  loading: boolean
}>()
const search = defineModel<string>('search', { required: true })
const status = defineModel<string>('status', { required: true })
const currency = defineModel<string>('currency', { required: true })
const emit = defineEmits<{
  filter: []
  showAll: []
}>()

const statusItems = computed(() => [
  selectItem('Alle Status', ''),
  ...Object.entries(financeStatuses).map(([value, label]) => selectItem(label, value)),
])
const currencyItems = computed(() => [
  selectItem('Alle Währungen', ''),
  ...financeCurrencies.map((code) => selectItem(code, code)),
])
</script>
<template>
  <div v-if="linked" class="flex flex-wrap items-center justify-between gap-2 border-b p-4">
    <h2 class="font-semibold">Verlinkte Rechnung</h2>
    <UButton color="primary" variant="link" @click="emit('showAll')">Alle Rechnungen</UButton>
  </div>
  <UForm
    v-else
    :state="{ search, status, currency }"
    :loading-auto="false"
    class="grid gap-2 border-b p-4 sm:grid-cols-2 xl:grid-cols-[1fr_auto_auto_auto]"
    @submit="emit('filter')"
  >
    <SearchField
      v-model="search"
      label="Rechnungen durchsuchen"
      placeholder="Nummer, Name oder Notiz"
      maxlength="160"
    />
    <USelect
      :model-value="toSelectValue(status)"
      :items="statusItems"
      value-key="value"
      label-key="label"
      aria-label="Rechnungsstatus"
      @update:model-value="status = fromSelectValue($event)"
    />
    <USelect
      :model-value="toSelectValue(currency)"
      :items="currencyItems"
      value-key="value"
      label-key="label"
      aria-label="Währung"
      @update:model-value="currency = fromSelectValue($event)"
    />
    <UButton
      type="submit"
      color="primary"
      variant="solid"
      icon="i-lucide-sliders-horizontal"
      :disabled="loading"
      >Filtern</UButton
    >
  </UForm>
</template>
