<script setup lang="ts">
defineProps<{
  notice: string
  noticeTone: 'success' | 'info' | 'warning' | 'error'
  bulkNotice: string
  bulkError: string
  scanCapped: boolean
}>()
</script>

<template>
  <UAlert
    v-if="notice"
    :color="noticeTone"
    variant="subtle"
    role="status"
    :description="notice"
    class="mx-5 mt-4"
  />
  <UAlert
    v-if="bulkNotice"
    color="success"
    variant="subtle"
    role="status"
    :description="bulkNotice"
    class="mx-5 mt-4"
  />
  <UAlert
    v-if="bulkError"
    color="error"
    variant="subtle"
    role="alert"
    :description="bulkError"
    class="mx-5 mt-4"
  />
  <UAlert
    v-if="scanCapped"
    color="warning"
    variant="subtle"
    role="status"
    description="Es wurden die ersten 1.000 Konten durchsucht. Bitte grenze die Suche ein, um weitere Einträge zu prüfen."
    class="mx-5 mt-4"
  />
</template>
