<script setup lang="ts">
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { Copy, GripVertical, LockKeyhole, Pencil, Trash2 } from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import { featureAccent, type FeatureAccentTone } from '~/lib/feature-accents'
import { jobStatus } from '~/lib/jobs'
import { cn } from '~/lib/utils'
import type { Offer } from '~/lib/job-board'
const props = defineProps<{
  status: Offer['status']
  cards: Offer[]
  busy: boolean
  drag?: Offer
  lecturers?: ReadonlyMap<string, string[]>
  bulkMode?: boolean
  canBulkDelete?: boolean
  selectedIds?: ReadonlySet<string>
}>()
const emit = defineEmits<{
  move: [card: Offer, status: string]
  drag: [card?: Offer]
  drop: [target: Offer['status']]
  toggleSelect: [id: string]
  selectColumn: [status: Offer['status']]
  edit: [card: Offer]
  duplicate: [card: Offer]
  remove: [card: Offer]
}>()
const limit = ref(24)
const tones: Record<Offer['status'], FeatureAccentTone> = {
  draft: 'lilac',
  published: 'mint',
  filled: 'blue',
  archived: 'peach',
}
const accent = computed(() => featureAccent(tones[props.status] ?? 'blue'))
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
function selectable(row: Offer) {
  return mutable(row) || Boolean(props.canBulkDelete && row.status !== 'filled' && row.confirmed_count === 0)
}
const hasSelectableCards = computed(() => props.cards.some(selectable))
function assignedNames(card: Offer): string[] {
  const mapped = props.lecturers?.get(card.id)
  if (mapped?.length) return mapped
  return card.assigned_lecturers.map((lecturer) => lecturer.name).filter(Boolean)
}
</script>
<template>
  <section
    :aria-label="jobStatus[status]"
    :class="
      cn(
        'flex min-w-0 flex-col rounded-2xl border border-t-4 border-hairline/80 bg-surface-muted/40 p-3 xl:max-h-[calc(100dvh-16rem)]',
        accent.top,
        target && 'ring-2 ring-ring',
      )
    "
    @dragover="target && $event.preventDefault()"
    @drop.prevent="target && $emit('drop', status)"
  >
    <div class="mb-3 flex shrink-0 flex-wrap items-center justify-between gap-2">
      <h2 class="flex items-center gap-2 font-display font-bold tracking-tight">
        {{ jobStatus[status] }}
        <span :class="cn('rounded-full px-2.5 py-0.5 text-xs font-semibold tabular-nums', accent.chip)">{{
          cards.length
        }}</span>
      </h2>
      <Button
        v-if="bulkMode && hasSelectableCards"
        variant="ghost"
        size="sm"
        shape="pill"
        class="h-7 px-2.5 text-xs font-medium"
        :disabled="busy"
        @click="emit('selectColumn', status)"
      >
        Spalte wählen
      </Button>
    </div>
    <div class="min-w-0 xl:min-h-0 xl:flex-1 xl:overflow-y-auto xl:pr-1">
      <ul class="space-y-3">
        <li
          v-for="card in cards.slice(0, limit)"
          :key="card.id"
          :class="
            cn(
              'space-y-3 rounded-xl border border-hairline/80 bg-card p-3 text-sm shadow-xs transition-shadow duration-150 hover:shadow-md',
              bulkMode && selectedIds?.has(card.id) && 'border-primary/60 ring-2 ring-primary/30',
            )
          "
        >
          <div class="flex items-start gap-2">
            <Checkbox
              v-if="bulkMode"
              :model-value="!!selectedIds?.has(card.id)"
              :disabled="busy || !selectable(card)"
              :aria-label="
                selectable(card) ? `Auftrag auswählen: ${card.title}` : `Auswahl gesperrt: ${card.title}`
              "
              class="min-h-8 min-w-0 flex-1 items-start gap-2.5"
              @update:model-value="emit('toggleSelect', card.id)"
            >
              <span class="font-medium wrap-anywhere">{{ card.title }}</span>
            </Checkbox>
            <template v-else>
              <span
                v-if="mutable(card)"
                aria-hidden="true"
                class="shrink-0 cursor-grab text-muted-foreground"
                :draggable="!busy"
                @dragstart="$emit('drag', card)"
                @dragend="$emit('drag')"
                ><GripVertical class="size-5"
              /></span>
              <LockKeyhole
                v-else
                class="mt-0.5 size-4 shrink-0 text-muted-foreground"
                aria-label="Status gesperrt"
              />
              <RouterLink
                class="min-w-0 font-medium wrap-anywhere hover:underline"
                :to="{ path: '/job-board', query: { job: card.id } }"
                >{{ card.title }}</RouterLink
              >
            </template>
          </div>
          <p class="text-xs text-muted-foreground tabular-nums">
            {{ card.confirmed_count }} von {{ card.capacity }} Plätzen belegt
          </p>
          <p v-if="assignedNames(card).length" class="text-xs text-muted-foreground wrap-anywhere">
            Lehrkräfte: {{ assignedNames(card).join(', ') }}
          </p>
          <div v-if="!bulkMode" class="grid gap-2">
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
            <div class="flex flex-wrap items-center gap-1.5">
              <Button
                v-if="card.status !== 'archived'"
                type="button"
                variant="ghost"
                size="sm"
                shape="pill"
                class="h-7 gap-1 px-2 text-xs"
                :disabled="busy"
                :aria-label="`Auftrag bearbeiten: ${card.title}`"
                @click="emit('edit', card)"
              >
                <Pencil class="size-3.5" aria-hidden="true" />
                Bearbeiten
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                shape="pill"
                class="h-7 gap-1 px-2 text-xs"
                :disabled="busy"
                :aria-label="`Auftrag duplizieren: ${card.title}`"
                @click="emit('duplicate', card)"
              >
                <Copy class="size-3.5" aria-hidden="true" />
                Duplizieren
              </Button>
              <Button
                v-if="canBulkDelete"
                type="button"
                variant="ghost"
                size="sm"
                shape="pill"
                class="h-7 gap-1 px-2 text-xs text-danger hover:bg-danger/10"
                :disabled="busy"
                :aria-label="`Auftrag endgültig löschen: ${card.title}`"
                @click="emit('remove', card)"
              >
                <Trash2 class="size-3.5" aria-hidden="true" />
                Löschen
              </Button>
            </div>
          </div>
        </li>
      </ul>
      <InfiniteSentinel v-if="cards.length > limit" @visible="limit += 24" />
      <p v-if="!cards.length" class="text-sm text-muted-foreground">Keine Aufträge</p>
    </div>
  </section>
</template>
