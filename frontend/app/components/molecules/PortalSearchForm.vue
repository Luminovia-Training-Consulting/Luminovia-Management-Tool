<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Select from '~/components/ui/Select.vue'
import { categories, validSearch } from '~/lib/portal-search'
const term = defineModel<string>('term', { required: true })
const category = defineModel<string>('category', { required: true })
defineProps<{ busy: boolean }>()
defineEmits<{ submit: [] }>()
</script>
<template>
  <form
    role="search"
    class="grid gap-3 md:grid-cols-[minmax(0,1fr)_minmax(10rem,15rem)_auto] items-end"
    @submit.prevent="$emit('submit')"
  >
    <label class="grid gap-1.5 text-sm font-medium"
      >Suchbegriff
      <SearchField
        v-model="term"
        label="Suchbegriff"
        placeholder="Mindestens zwei Zeichen"
        autocomplete="off"
        maxlength="100"
      />
    </label>
    <label class="grid gap-1.5 text-sm font-medium"
      >Bereich
      <Select v-model="category"
        ><option value="">Alle Bereiche</option>
        <option v-for="(label, id) in categories" :key="id" :value="id">{{ label }}</option></Select
      >
    </label>
    <Button type="submit" :disabled="busy || !validSearch({ term, category })">Suchen</Button>
  </form>
</template>
