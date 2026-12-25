<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { computed, ref, watch } from 'vue'
import { forumCategorySchema, type ForumAction, type ForumCategory } from '~/lib/forum'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
const props = defineProps<{ categories: ForumCategory[]; busy: boolean }>()
defineEmits<{ action: [value: ForumAction] }>()
const id = ref('')
const blank = () => ({ slug: '', label_de: '', label_en: '', archived: false })
const value = ref(blank())
const categoryItems = computed(() => [
  selectItem('Neue Kategorie', ''),
  ...props.categories.map((row) =>
    selectItem(`${row.label_de} ${row.archived ? '· Archiv' : ''}`.trim(), row.id),
  ),
])
watch(id, (key) => {
  value.value = { ...(props.categories.find((item) => item.id === key) ?? blank()) }
})
</script>
<template>
  <PortalDisclosure trigger-class="font-medium" label="Kategorien verwalten">
    <form
      class="mt-4 grid gap-3"
      @submit.prevent="$emit('action', { action: 'category', value, id: id || null })"
    >
      <label
        >Kategorie<USelect
          :model-value="toSelectValue(id)"
          :items="categoryItems"
          value-key="value"
          label-key="label"
          @update:model-value="id = fromSelectValue($event)"
      /></label>
      <label
        >Kürzel<UInput v-model="value.slug" required maxlength="80" placeholder="z. B. lehrmaterial"
      /></label>
      <label>Bezeichnung auf Deutsch<UInput v-model="value.label_de" required maxlength="120" /></label>
      <label>Bezeichnung auf Englisch<UInput v-model="value.label_en" required maxlength="120" /></label>
      <div class="flex flex-wrap gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          :aria-pressed="value.archived"
          @click="value.archived = !value.archived"
          >{{ value.archived ? 'Archiviert' : 'Aktiv' }}</UButton
        >
        <UButton type="submit" :disabled="busy || !forumCategorySchema.safeParse(value).success"
          >Kategorie speichern</UButton
        >
      </div>
    </form>
  </PortalDisclosure>
</template>
