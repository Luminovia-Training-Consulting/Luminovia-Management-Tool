<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'

defineProps<{
  count: number
  target?: string
  manager: boolean
  mine: boolean
  busy: boolean
}>()
const query = defineModel<string>('query', { required: true })
const emit = defineEmits<{
  resetLimit: []
  toggleMine: []
  retry: []
}>()
</script>
<template>
  <SearchField
    v-model="query"
    label="Verträge suchen"
    placeholder="Titel oder Name"
    @update:model-value="emit('resetLimit')"
  />
  <div class="flex flex-wrap items-center gap-2 text-sm">
    <span class="text-muted-foreground tabular-nums">{{ count }} Verträge · Zeiten in Europe/Berlin</span>
    <Button v-if="target" variant="outline" size="sm" shape="pill" as-child
      ><NuxtLink to="/admin/contracts">Alle Personen</NuxtLink></Button
    >
    <Button
      v-else-if="manager"
      :variant="mine ? 'tinted' : 'outline'"
      size="sm"
      shape="pill"
      :aria-pressed="mine"
      @click="emit('toggleMine')"
      >{{ mine ? 'Alle Personen' : 'Nur meine Verträge' }}</Button
    >
    <Button variant="ghost" size="sm" shape="pill" :disabled="busy" @click="emit('retry')"
      >Aktualisieren</Button
    >
  </div>
</template>
