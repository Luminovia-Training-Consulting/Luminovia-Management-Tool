<script setup lang="ts">
import { computed } from 'vue'
import { states } from '~/lib/announcements'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import SearchField from '~/components/atoms/SearchField.vue'

defineProps<{ busy: boolean }>()
const search = defineModel<string>('search', { required: true })
const selected = defineModel<string>('selected', { required: true })
const emit = defineEmits<{ filter: [] }>()

const stateItems = computed(() => [
  selectItem('Alle', ''),
  ...Object.entries(states).map(([value, label]) => selectItem(label, value)),
])

function onStatusChange(value: unknown) {
  selected.value = fromSelectValue(value)
  emit('filter')
}
</script>
<template>
  <UForm
    :state="{ search, selected }"
    :loading-auto="false"
    class="flex flex-wrap gap-2"
    @submit="emit('filter')"
  >
    <SearchField
      v-model="search"
      label="Ankündigungen suchen"
      class="w-full sm:min-w-40 sm:flex-1"
      placeholder="Ankündigungen suchen"
      maxlength="160"
    />
    <USelect
      :model-value="toSelectValue(selected)"
      :items="stateItems"
      value-key="value"
      label-key="label"
      class="w-full md:w-48"
      aria-label="Status"
      @update:model-value="onStatusChange"
    />
    <UButton type="submit" color="neutral" variant="outline" class="rounded-full" :disabled="busy"
      >Filtern</UButton
    >
  </UForm>
</template>
