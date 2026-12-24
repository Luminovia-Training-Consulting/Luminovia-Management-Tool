<script setup lang="ts">
import type { CourseTemplate } from '~/lib/template-library'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import TemplateRow from '~/components/molecules/TemplateRow.vue'

defineProps<{
  total: number
  items: { row: CourseTemplate; removable: boolean }[]
  selectedId?: string
  loading: boolean
  listFailure?: 'denied' | 'unavailable'
  more: boolean
  saving: boolean
  owners?: ReadonlyMap<string, string>
}>()

defineEmits<{
  select: [row: CourseTemplate]
  review: [row: CourseTemplate]
  load: []
}>()
</script>

<template>
  <section class="min-w-0 space-y-4" aria-label="Geladene Kursvorlagen">
    <header class="flex flex-wrap items-center justify-between gap-2 px-1">
      <h3 class="font-display text-lg font-semibold tracking-tight">Geladene Vorlagen</h3>
      <span class="text-xs text-muted-foreground" aria-live="polite"
        >{{ items.length }} von {{ total }} geladenen Vorlagen</span
      >
    </header>
    <ul v-if="items.length" class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-4">
      <TemplateRow
        v-for="item in items"
        :key="item.row.id"
        :item="item.row"
        :selected="selectedId === item.row.id"
        :removable="item.removable"
        :busy="saving"
        :owner-name="item.row.owner_organisation_id ? owners?.get(item.row.owner_organisation_id) : undefined"
        @select="$emit('select', item.row)"
        @review="$emit('review', item.row)"
      />
    </ul>
    <AsyncState v-if="loading" state="loading" :variant="items.length ? 'inline' : 'cards'" />
    <AsyncState v-else-if="listFailure" :state="listFailure" @retry="$emit('load')" />
    <AsyncState v-else-if="!items.length" state="empty" message="Keine passenden Vorlagen geladen." />
    <InfiniteSentinel v-if="more && !loading && !listFailure" @visible="$emit('load')" />
  </section>
</template>
