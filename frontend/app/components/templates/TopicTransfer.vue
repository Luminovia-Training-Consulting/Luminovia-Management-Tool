<script setup lang="ts">
import { computed } from 'vue'
import type { AdminContext } from '~/lib/admin'
import { topicPreview, exportTopics, batchSize, importTopic, type TaxonomyTopic } from '~/lib/topics'
import { taxonomyColumns } from '../../../shared/operations/taxonomy'
import TableTransfer from './TableTransfer.vue'
const props = defineProps<{ ctx: AdminContext; items: TaxonomyTopic[] }>()
const emit = defineEmits<{ changed: [] }>()
const active = computed(() => props.items.filter((t) => !t.archived_at))
</script>
<template>
  <TableTransfer
    v-slot="{ run, busy }"
    label="JSON-Import und Export"
    name="taxonomy"
    :ctx="ctx"
    :headers="taxonomyColumns"
    :read="topicPreview"
    :save="(row) => importTopic(ctx, row)"
    @changed="emit('changed')"
  >
    <p>
      Aktive Suchtreffer in Gruppen bis {{ batchSize }} Einträge. Enthalten sind beide Namen, Typ, Aliasse und
      Beschreibungen. Hierarchie und Kursverweise bleiben im Portal.
    </p>
    <div class="flex flex-wrap gap-2">
      <UButton
        v-for="page in Math.ceil(active.length / batchSize)"
        :key="page"
        type="button"
        color="neutral"
        variant="outline"
        :disabled="busy"
        @click="run(() => exportTopics(ctx, active, (page - 1) * batchSize))"
        >JSON {{ (page - 1) * batchSize + 1 }}–{{ Math.min(active.length, page * batchSize) }}</UButton
      >
    </div>
  </TableTransfer>
</template>
