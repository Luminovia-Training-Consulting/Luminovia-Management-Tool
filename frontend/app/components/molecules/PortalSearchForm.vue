<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { categories, validSearch } from '~/lib/portal-search'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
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
const categoryItems = computed(() => [
  ...(!props.allowedCategories ? [selectItem('Alle Bereiche', '')] : []),
  ...visibleCategories.value.map(([id, label]) => selectItem(label, id)),
])
const selectedCategory = computed({
  get: () => toSelectValue(category.value),
  set: (value: string) => {
    category.value = fromSelectValue(value)
  },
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
      <USelect v-model="selectedCategory" :items="categoryItems" class="w-full" />
    </label>
    <UButton type="submit" class="rounded-full" :disabled="busy || !validSearch({ term, category })">
      Suchen
    </UButton>
  </form>
</template>
