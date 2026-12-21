<script setup lang="ts">
import { RefreshCw } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'

defineProps<{
  showActions: boolean
  busy: boolean
  hasDraft: boolean
  loading: boolean
}>()
const query = defineModel<string>('query', { required: true })
const emit = defineEmits<{
  openRequests: []
  reload: []
}>()
</script>
<template>
  <header class="flex flex-wrap items-center gap-2">
    <SearchField
      v-model="query"
      class="min-w-36 flex-1"
      label="Auftrag suchen"
      placeholder="Auftrag suchen"
    />
    <Button v-if="showActions" variant="outline" as-child
      ><RouterLink :to="{ query: { view: 'appeals' } }">Einsprüche</RouterLink></Button
    >
    <Button v-if="showActions" variant="outline" :disabled="busy || hasDraft" @click="emit('openRequests')"
      >Rückgaben prüfen</Button
    >
    <Button
      size="icon"
      variant="outline"
      :disabled="busy || loading"
      aria-label="Board aktualisieren"
      @click="emit('reload')"
      ><RefreshCw aria-hidden="true"
    /></Button>
  </header>
</template>
