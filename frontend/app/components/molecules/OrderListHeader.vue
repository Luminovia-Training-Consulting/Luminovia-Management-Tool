<script setup lang="ts">
import { ChevronLeft, ChevronRight, RefreshCw } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'

defineProps<{
  receipt: string
  month: Date | null
  monthLabel: string
  showLimitNotice: boolean
}>()
const query = defineModel<string>('query', { required: true })
const emit = defineEmits<{
  refresh: []
  upcoming: []
  move: [delta: number]
}>()
</script>
<template>
  <header class="space-y-4 border-b border-hairline/80 surface-hero tone-peach p-5">
    <Alert v-if="receipt" tone="info">{{ receipt }}</Alert>
    <div class="flex items-center justify-between gap-3">
      <h2 class="font-display text-xl font-semibold tracking-tight">Meine Aufträge</h2>
      <Button
        variant="tinted"
        size="icon"
        shape="pill"
        aria-label="Aufträge aktualisieren"
        @click="emit('refresh')"
        ><RefreshCw aria-hidden="true"
      /></Button>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <Button
        shape="pill"
        :variant="month ? 'outline' : 'default'"
        :aria-pressed="!month"
        @click="emit('upcoming')"
        >Bevorstehend</Button
      >
      <Button v-if="!month" variant="outline" shape="pill" @click="emit('move', 0)">Monatsansicht</Button>
      <template v-else>
        <Button
          variant="outline"
          size="icon"
          shape="pill"
          aria-label="Vorheriger Monat"
          @click="emit('move', -1)"
          ><ChevronLeft aria-hidden="true"
        /></Button>
        <span class="font-display text-sm font-semibold" aria-live="polite">{{ monthLabel }}</span>
        <Button
          variant="outline"
          size="icon"
          shape="pill"
          aria-label="Nächster Monat"
          @click="emit('move', 1)"
          ><ChevronRight aria-hidden="true"
        /></Button>
      </template>
    </div>
    <SearchField v-model="query" label="Geladene Aufträge durchsuchen" placeholder="Auftrag suchen" />
    <p v-if="showLimitNotice" class="text-xs text-muted-foreground">
      Die Liste ist auf 100 Aufträge begrenzt. Weitere Termine findest du in der Monatsansicht.
    </p>
  </header>
</template>
