<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { ref, watch } from 'vue'
import { forumCategorySchema, type ForumAction, type ForumCategory } from '~/lib/forum'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ categories: ForumCategory[]; busy: boolean }>()
defineEmits<{ action: [value: ForumAction] }>()
const id = ref('')
const blank = () => ({ slug: '', label_de: '', label_en: '', archived: false })
const value = ref(blank())
watch(id, (key) => {
  value.value = { ...(props.categories.find((item) => item.id === key) ?? blank()) }
})
</script>
<template>
  <Disclosure trigger-class="font-medium" label="Kategorien verwalten">
    <form
      class="mt-4 grid gap-3"
      @submit.prevent="$emit('action', { action: 'category', value, id: id || null })"
    >
      <label
        >Kategorie<Select v-model="id"
          ><option value="">Neue Kategorie</option>
          <option v-for="row in categories" :key="row.id" :value="row.id">
            {{ row.label_de }} {{ row.archived ? '· Archiv' : '' }}
          </option></Select
        ></label
      >
      <label
        >Kürzel<Input v-model="value.slug" required maxlength="80" placeholder="z. B. lehrmaterial"
      /></label>
      <label>Bezeichnung auf Deutsch<Input v-model="value.label_de" required maxlength="120" /></label>
      <label>Bezeichnung auf Englisch<Input v-model="value.label_en" required maxlength="120" /></label>
      <div class="flex flex-wrap gap-2">
        <Button variant="outline" :aria-pressed="value.archived" @click="value.archived = !value.archived">{{
          value.archived ? 'Archiviert' : 'Aktiv'
        }}</Button>
        <Button type="submit" :disabled="busy || !forumCategorySchema.safeParse(value).success"
          >Kategorie speichern</Button
        >
      </div>
    </form>
  </Disclosure>
</template>
