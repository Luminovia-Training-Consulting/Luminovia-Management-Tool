<script setup lang="ts">
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'

const emit = defineEmits<{ submit: [term: string] }>()
const term = ref('')
const hasTerm = computed(() => term.value.trim().length > 0)

function submit() {
  const value = term.value.trim()
  if (!value) return
  term.value = ''
  emit('submit', value)
}
</script>

<template>
  <UForm
    :state="{ term }"
    :loading-auto="false"
    role="search"
    aria-label="Portal-Suche"
    class="flex min-w-0 flex-wrap items-center gap-2"
    @submit="submit"
  >
    <SearchField
      v-model="term"
      label="Suchbegriff im Portal"
      placeholder="Kurse, Dateien, Personen, Chats …"
      autocomplete="off"
      maxlength="100"
      enterkeyhint="search"
      class="min-w-48 flex-1"
    />
    <UButton v-if="hasTerm" type="submit" class="rounded-full">Suchen</UButton>
    <UButton v-else to="/search" color="primary" variant="subtle" class="rounded-full">
      Erweiterte Suche
    </UButton>
  </UForm>
</template>
