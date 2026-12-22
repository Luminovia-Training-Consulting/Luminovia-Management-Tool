<script setup lang="ts">
import { ChevronRight, FileText } from 'lucide-vue-next'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { fileSize, kinds, scopes, statuses, type LibraryFile } from '~/lib/files'

defineProps<{
  rows: LibraryFile[]
  selecting: boolean
  selection: ReadonlySet<string>
  selectedId?: string
  batchActive: boolean
}>()

defineEmits<{
  toggle: [item: LibraryFile]
  inspect: [item: LibraryFile]
}>()
</script>

<template>
  <Card accent="pink" class="min-w-0 overflow-hidden rounded-2xl p-0">
    <ul class="divide-y divide-hairline/80">
      <li v-for="row in rows" :key="row.id">
        <Button
          variant="ghost"
          shape="square"
          class="h-auto w-full justify-start gap-3 rounded-none p-4 text-left whitespace-normal"
          :aria-pressed="selecting ? selection.has(row.id) : selectedId === row.id"
          :disabled="selecting && (batchActive || row.status !== 'clean' || !row.current_version_id)"
          @click="selecting ? $emit('toggle', row) : $emit('inspect', row)"
        >
          <Badge v-if="selecting && selection.has(row.id)">Ausgewählt</Badge>
          <FileText v-else class="shrink-0 text-tone" aria-hidden="true" />
          <span class="grid min-w-0 flex-1 gap-1">
            <strong class="wrap-anywhere">{{ row.original_name }}</strong>
            <span class="text-xs font-normal text-muted-foreground"
              >{{ kinds[row.kind as keyof typeof kinds] ?? row.kind }} · {{ scopes[row.scope] }} ·
              {{ fileSize(row.size_bytes) }}</span
            >
            <span
              v-if="row.personal_folder || row.personal_tags?.length"
              class="text-xs font-normal wrap-anywhere"
              >{{ [row.personal_folder, ...(row.personal_tags ?? [])].filter(Boolean).join(' · ') }}</span
            >
          </span>
          <Badge v-if="row.status !== 'clean'" variant="secondary">{{
            statuses[row.status] ?? row.status
          }}</Badge>
          <ChevronRight class="shrink-0 text-muted-foreground" aria-hidden="true" />
        </Button>
      </li>
    </ul>
  </Card>
</template>
