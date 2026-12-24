<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'

const props = defineProps<{
  count: number
  target?: string
  manager: boolean
  mine: boolean
  busy: boolean
  timeZone?: string
}>()
const query = defineModel<string>('query', { required: true })
const emit = defineEmits<{
  resetLimit: []
  toggleMine: []
  retry: []
}>()
const resolvedTimeZone = computed(
  () => props.timeZone || Intl.DateTimeFormat().resolvedOptions().timeZone || 'Europe/Berlin',
)
</script>
<template>
  <SearchField
    v-model="query"
    label="Verträge suchen"
    placeholder="Titel oder Name"
    @update:model-value="emit('resetLimit')"
  />
  <div class="flex flex-wrap items-center gap-2 text-sm">
    <span class="text-muted-foreground tabular-nums">
      {{ count }} Verträge · Zeiten in {{ resolvedTimeZone }}
    </span>
    <UButton
      v-if="target"
      to="/admin/contracts"
      color="neutral"
      variant="outline"
      size="sm"
      class="rounded-full"
      >Alle Personen</UButton
    >
    <UButton
      v-else-if="manager"
      :color="mine ? 'primary' : 'neutral'"
      :variant="mine ? 'soft' : 'outline'"
      size="sm"
      class="rounded-full"
      :aria-pressed="mine"
      @click="emit('toggleMine')"
      >{{ mine ? 'Alle Personen' : 'Nur meine Verträge' }}</UButton
    >
    <UButton
      color="neutral"
      variant="ghost"
      size="sm"
      class="rounded-full"
      :disabled="busy"
      @click="emit('retry')"
      >Aktualisieren</UButton
    >
  </div>
</template>
