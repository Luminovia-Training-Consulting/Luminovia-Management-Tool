<script setup lang="ts">
import { computed } from 'vue'
import Button from '~/components/ui/Button.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Select from '~/components/ui/Select.vue'
import { categories, validSearch } from '~/lib/portal-search'
const term = defineModel<string>('term', { required: true })
const category = defineModel<string>('category', { required: true })
const props = defineProps<{
  busy: boolean
  allowedCategories?: readonly (keyof typeof categories)[]
}>()
defineEmits<{ submit: [] }>()
const visibleCategories = computed(() => {
  const entries = Object.entries(categories) as Array<[keyof typeof categories, string]>
  if (!props.allowedCategories) return entries
  return entries.filter(([id]) => props.allowedCategories!.includes(id))
})
</script>
<template>
  <form
    role="search"
    class="grid gap-3 md:grid-cols-[minmax(0,1fr)_minmax(10rem,15rem)_auto] items-end"
    @submit.prevent="$emit('submit')"
  >
    <label class="grid gap-1 text-sm font-medium"
      >Suchbegriff
      <SearchField
        v-model="term"
        label="Suchbegriff"
        placeholder="Mindestens zwei Zeichen"
        autocomplete="off"
        maxlength="100"
      />
    </label>
    <label class="grid gap-1 text-sm font-medium"
      >Bereich
      <Select v-model="category"
        ><option v-if="!allowedCategories" value="">Alle Bereiche</option>
        <option v-for="[id, label] in visibleCategories" :key="id" :value="id">{{ label }}</option></Select
      >
    </label>
    <Button type="submit" shape="pill" :disabled="busy || !validSearch({ term, category })">Suchen</Button>
  </form>
</template>
