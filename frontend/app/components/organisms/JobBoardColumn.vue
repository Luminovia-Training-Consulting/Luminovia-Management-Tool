<script setup lang="ts">
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { GripVertical, LockKeyhole } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import { jobStatus } from '~/lib/jobs'
import type { Offer } from '~/lib/job-board'
const props = defineProps<{ status: Offer['status']; cards: Offer[]; busy: boolean; drag?: Offer }>()
const emit = defineEmits<{
  move: [card: Offer, status: string]
  drag: [card?: Offer]
  drop: [target: Offer['status']]
}>()
const limit = ref(24)
const target = computed(
  () => !!props.drag && props.drag.status !== props.status && props.status !== 'filled' && !props.busy,
)
function change(card: Offer, event: Event) {
  const select = event.target as HTMLSelectElement
  const status = select.value
  select.value = card.status
  emit('move', card, status)
}
function mutable(row: Offer) {
  return row.status !== 'filled' && row.can_transition && row.confirmed_count === 0
}
</script>
<template>
  <section
    :aria-label="jobStatus[status]"
    :class="{ 'ring-2 ring-ring': target }"
    class="min-w-0 rounded-lg border bg-muted/40 p-3"
    @dragover="target && $event.preventDefault()"
    @drop.prevent="target && $emit('drop', status)"
  >
    <h2 class="mb-3 flex justify-between font-semibold">
      {{ jobStatus[status] }} <span class="text-muted-foreground">{{ cards.length }}</span>
    </h2>
    <ul class="space-y-3">
      <li
        v-for="card in cards.slice(0, limit)"
        :key="card.id"
        class="space-y-3 rounded-lg border bg-card p-3 text-sm shadow-sm"
      >
        <div class="flex items-start gap-2">
          <span
            v-if="mutable(card)"
            aria-hidden="true"
            class="shrink-0 cursor-grab text-muted-foreground"
            :draggable="!busy"
            @dragstart="$emit('drag', card)"
            @dragend="$emit('drag')"
            ><GripVertical class="size-5"
          /></span>
          <LockKeyhole v-else class="size-4 shrink-0 text-muted-foreground" aria-label="Status gesperrt" />
          <RouterLink
            class="font-medium wrap-anywhere hover:underline"
            :to="{ path: '/job-board', query: { job: card.id } }"
            >{{ card.title }}</RouterLink
          >
        </div>
        <p class="text-xs text-muted-foreground">
          {{ card.confirmed_count }} von {{ card.capacity }} Plätzen belegt
        </p>
        <Select
          v-if="mutable(card)"
          :model-value="card.status"
          :aria-label="'Status für ' + card.title"
          :disabled="busy"
          @change="change(card, $event)"
        >
          <option value="draft">Entwurf</option>
          <option value="published">Veröffentlicht</option>
          <option value="archived">Archiviert</option>
        </Select>
      </li>
    </ul>
    <Button v-if="cards.length > limit" variant="outline" class="mt-3" @click="limit += 24"
      >Weitere laden</Button
    >
    <p v-if="!cards.length" class="text-sm text-muted-foreground">Keine Aufträge</p>
  </section>
</template>
