<script setup lang="ts">
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'
import Button from '~/components/ui/Button.vue'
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
  <form
    role="search"
    aria-label="Portal-Suche"
    class="flex min-w-0 flex-wrap items-center gap-2"
    @submit.prevent="submit"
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
    <Button v-if="hasTerm" type="submit" shape="pill">Suchen</Button>
    <Button v-else as-child variant="tinted" shape="pill">
      <RouterLink to="/search">Erweiterte Suche</RouterLink>
    </Button>
  </form>
</template>
