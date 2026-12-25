<script setup lang="ts">
defineProps<{
  bookmarkedCount: number
  onlyBookmarked: boolean
  hasItems: boolean
  isInternal: boolean
  canCreate?: boolean
}>()

const emit = defineEmits<{
  toggleBookmarked: []
  exportCsv: []
  openHub: []
  create: []
}>()
</script>

<template>
  <div class="flex flex-wrap items-center justify-end gap-2">
    <UButton
      v-if="canCreate"
      type="button"
      color="primary"
      variant="solid"
      size="sm"
      icon="i-lucide-plus"
      class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
      @click="emit('create')"
    >
      Neuer Auftrag
    </UButton>
    <UButton
      v-if="bookmarkedCount || onlyBookmarked"
      type="button"
      :color="onlyBookmarked ? 'primary' : 'neutral'"
      :variant="onlyBookmarked ? 'soft' : 'outline'"
      size="sm"
      icon="i-lucide-bookmark"
      class="rounded-full"
      :aria-pressed="onlyBookmarked"
      @click="emit('toggleBookmarked')"
    >
      Nur gemerkte ({{ bookmarkedCount }})
    </UButton>
    <UButton
      type="button"
      color="neutral"
      variant="outline"
      size="sm"
      icon="i-lucide-download"
      class="rounded-full"
      :disabled="!hasItems"
      @click="emit('exportCsv')"
    >
      CSV-Export
    </UButton>
    <UButton
      v-if="isInternal"
      type="button"
      color="neutral"
      variant="outline"
      size="sm"
      icon="i-lucide-sparkles"
      class="rounded-full border-primary/30 bg-primary/5 text-primary hover:bg-primary/10"
      @click="emit('openHub')"
    >
      Empfehlungen & Favoriten
    </UButton>
  </div>
</template>
