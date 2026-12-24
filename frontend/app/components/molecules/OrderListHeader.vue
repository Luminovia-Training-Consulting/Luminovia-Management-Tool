<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'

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
    <UAlert v-if="receipt" color="info" variant="soft" role="status" :title="receipt" />
    <div class="flex items-center justify-between gap-3">
      <h2 class="font-display text-xl font-semibold tracking-tight">Meine Aufträge</h2>
      <UButton
        color="primary"
        variant="soft"
        size="sm"
        square
        icon="i-lucide-refresh-cw"
        class="size-11 rounded-full"
        aria-label="Aufträge aktualisieren"
        @click="emit('refresh')"
      />
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        :color="month ? 'neutral' : 'primary'"
        :variant="month ? 'outline' : 'solid'"
        class="rounded-full"
        :aria-pressed="!month"
        @click="emit('upcoming')"
        >Bevorstehend</UButton
      >
      <UButton v-if="!month" color="neutral" variant="outline" class="rounded-full" @click="emit('move', 0)"
        >Monatsansicht</UButton
      >
      <template v-else>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          square
          icon="i-lucide-chevron-left"
          class="size-11 rounded-full"
          aria-label="Vorheriger Monat"
          @click="emit('move', -1)"
        />
        <span class="font-display text-sm font-semibold" aria-live="polite">{{ monthLabel }}</span>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          square
          icon="i-lucide-chevron-right"
          class="size-11 rounded-full"
          aria-label="Nächster Monat"
          @click="emit('move', 1)"
        />
      </template>
    </div>
    <SearchField v-model="query" label="Geladene Aufträge durchsuchen" placeholder="Auftrag suchen" />
    <p v-if="showLimitNotice" class="text-xs text-muted-foreground">
      Die Liste ist auf 100 Aufträge begrenzt. Weitere Termine findest du in der Monatsansicht.
    </p>
  </header>
</template>
