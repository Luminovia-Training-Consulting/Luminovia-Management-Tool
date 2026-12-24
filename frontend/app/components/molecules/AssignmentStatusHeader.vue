<script setup lang="ts">
defineProps<{
  writable: boolean
  isPlanningOnly: boolean
  notice: string
  actionError: string
  loading: boolean
  busy: boolean
  loadError: string
  selected: string
}>()

defineEmits<{
  refresh: []
  showAll: []
}>()
</script>

<template>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <h3 class="text-base font-semibold">Kursaufgaben</h3>
    <UButton color="neutral" variant="outline" size="sm" :disabled="loading || busy" @click="$emit('refresh')"
      >Aufgaben aktualisieren</UButton
    >
  </div>

  <p v-if="!writable" class="text-xs text-muted-foreground">Aufgaben sind derzeit schreibgeschützt.</p>
  <p v-if="isPlanningOnly" class="text-xs text-muted-foreground">
    Plane Kursaufgaben und Fristen. Das Lehrteam bearbeitet die Abgaben und Bewertungen.
  </p>
  <p v-if="notice" role="status" class="text-success">{{ notice }}</p>
  <p v-if="actionError" role="alert" class="text-danger">{{ actionError }}</p>
  <p v-if="loading" role="status" class="text-muted-foreground">Aufgaben werden geladen …</p>
  <div v-if="loadError" role="alert" class="grid gap-2">
    <p class="text-danger">{{ loadError }}</p>
    <div class="flex flex-wrap gap-2">
      <UButton color="neutral" variant="outline" size="sm" @click="$emit('refresh')"
        >Erneut versuchen</UButton
      >
      <UButton v-if="selected" color="neutral" variant="ghost" size="sm" @click="$emit('showAll')"
        >Alle Aufgaben anzeigen</UButton
      >
    </div>
  </div>
</template>
