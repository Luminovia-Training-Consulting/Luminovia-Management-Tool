<script setup lang="ts">
import type { CourseTemplate } from '~/lib/template-library'
import AsyncState from '~/components/molecules/AsyncState.vue'
import TemplateRow from '~/components/molecules/TemplateRow.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'

defineProps<{
  total: number
  items: { row: CourseTemplate; removable: boolean }[]
  selectedId?: string
  loading: boolean
  listFailure?: 'denied' | 'unavailable'
  more: boolean
  saving: boolean
}>()

defineEmits<{
  select: [row: CourseTemplate]
  review: [row: CourseTemplate]
  load: []
}>()
</script>

<template>
  <Card class="min-w-0 space-y-3">
    <header class="flex items-center justify-between gap-2">
      <h2 class="font-semibold">Kursvorlagen</h2>
      <span class="text-xs text-muted-foreground" aria-live="polite"
        >{{ items.length }} von {{ total }} geladenen Vorlagen</span
      >
    </header>
    <ul v-if="items.length" class="divide-y divide-hairline">
      <TemplateRow
        v-for="item in items"
        :key="item.row.id"
        :item="item.row"
        :selected="selectedId === item.row.id"
        :removable="item.removable"
        :busy="saving"
        @select="$emit('select', item.row)"
        @review="$emit('review', item.row)"
      />
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="listFailure" :state="listFailure" @retry="$emit('load')" />
    <AsyncState v-else-if="!items.length" state="empty" message="Keine passenden Vorlagen geladen." />
    <Button v-if="more && !loading && !listFailure" class="w-full" variant="outline" @click="$emit('load')">
      Weitere Vorlagen laden
    </Button>
  </Card>
</template>
