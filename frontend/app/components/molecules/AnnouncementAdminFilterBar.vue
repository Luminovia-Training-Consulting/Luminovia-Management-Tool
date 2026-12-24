<script setup lang="ts">
import { states } from '~/lib/announcements'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'

defineProps<{ busy: boolean }>()
const search = defineModel<string>('search', { required: true })
const selected = defineModel<string>('selected', { required: true })
const emit = defineEmits<{ filter: [] }>()
</script>
<template>
  <form class="flex flex-wrap gap-2" @submit.prevent="emit('filter')">
    <SearchField
      v-model="search"
      label="Ankündigungen suchen"
      class="w-full sm:min-w-40 sm:flex-1"
      placeholder="Ankündigungen suchen"
      maxlength="160"
    />
    <Select v-model="selected" class="w-full md:w-48" aria-label="Status" @update:model-value="emit('filter')"
      ><option value="">Alle</option>
      <option v-for="(label, value) in states" :key="value" :value="value">{{ label }}</option></Select
    >
    <Button type="submit" variant="outline" shape="pill" :disabled="busy">Filtern</Button>
  </form>
</template>
