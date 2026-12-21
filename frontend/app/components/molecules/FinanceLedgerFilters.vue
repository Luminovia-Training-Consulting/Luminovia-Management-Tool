<script setup lang="ts">
import { SlidersHorizontal } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import { financeCurrencies, financeStatuses } from '~/lib/finance'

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
</script>
<template>
  <div v-if="linked" class="flex flex-wrap items-center justify-between gap-2 border-b p-4">
    <h2 class="font-semibold">Verlinkte Rechnung</h2>
    <Button variant="link" @click="emit('showAll')">Alle Rechnungen</Button>
  </div>
  <form
    v-else
    class="grid gap-2 border-b p-4 sm:grid-cols-2 xl:grid-cols-[1fr_auto_auto_auto]"
    @submit.prevent="emit('filter')"
  >
    <SearchField
      v-model="search"
      label="Rechnungen durchsuchen"
      placeholder="Nummer, Name oder Notiz"
      maxlength="160"
    />
    <Select v-model="status" aria-label="Rechnungsstatus">
      <option value="">Alle Status</option>
      <option v-for="(label, value) in financeStatuses" :key="value" :value="value">{{ label }}</option>
    </Select>
    <Select v-model="currency" aria-label="Währung">
      <option value="">Alle Währungen</option>
      <option v-for="code in financeCurrencies" :key="code" :value="code">{{ code }}</option>
    </Select>
    <Button type="submit" :disabled="loading"><SlidersHorizontal aria-hidden="true" />Filtern</Button>
  </form>
</template>
