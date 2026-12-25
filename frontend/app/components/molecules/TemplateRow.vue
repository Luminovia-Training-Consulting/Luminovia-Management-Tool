<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed, ref } from 'vue'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { templateName, type CourseTemplate } from '~/lib/template-library'
import { cn } from '~/lib/utils'

const props = defineProps<{
  item: CourseTemplate
  selected: boolean
  removable: boolean
  busy: boolean
  ownerName?: string
  selectable?: boolean
  checked?: boolean
  editable?: boolean
}>()
const emit = defineEmits<{
  select: []
  review: []
  edit: []
  duplicate: []
  toggleArchive: []
  toggleSelect: [id: string, shiftKey: boolean]
}>()
const shiftPressed = ref(false)
const accent = computed(() => featureAccent(props.item.id))
const hasActions = computed(() => Boolean(props.editable || props.removable))
const actionItems = computed<DropdownMenuItem[][]>(() => {
  const groups: DropdownMenuItem[][] = []
  if (props.editable) {
    groups.push([
      { label: 'Bearbeiten', icon: 'i-lucide-pencil', disabled: props.busy, onSelect: () => emit('edit') },
      {
        label: 'Duplizieren',
        icon: 'i-lucide-copy',
        disabled: props.busy,
        onSelect: () => emit('duplicate'),
      },
    ])
    groups.push([
      {
        label: props.item.archived_at ? 'Wiederherstellen' : 'Archivieren',
        icon: props.item.archived_at ? 'i-lucide-archive-restore' : 'i-lucide-archive',
        disabled: props.busy,
        onSelect: () => emit('toggleArchive'),
      },
    ])
  }
  if (props.removable) {
    groups.push([
      {
        label: 'Löschen',
        icon: 'i-lucide-trash-2',
        color: 'error',
        disabled: props.busy,
        onSelect: () => emit('review'),
      },
    ])
  }
  return groups
})
function onToggle() {
  const withShift = shiftPressed.value
  shiftPressed.value = false
  emit('toggleSelect', props.item.id, withShift)
}
</script>

<template>
  <li
    :class="
      cn(
        'list-row-virtual group relative flex h-full min-w-0 flex-col rounded-2xl border border-hairline/90 p-5 shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:shadow-md motion-reduce:hover:translate-y-0',
        accentCardClass(accent),
        (selected || checked) && 'ring-2 ring-primary/45',
      )
    "
  >
    <div
      v-if="selectable"
      class="absolute top-3.5 left-3.5 z-10"
      @pointerdown.capture="shiftPressed = $event.shiftKey"
      @click.stop
    >
      <UCheckbox
        :model-value="Boolean(checked)"
        :disabled="busy"
        :aria-label="templateName(item) + ' auswählen'"
        class="min-h-11 min-w-11 items-center justify-center rounded-lg bg-default/85 p-1 backdrop-blur-xs lg:min-h-8 lg:min-w-8"
        @update:model-value="onToggle"
      />
    </div>
    <div v-if="hasActions" class="absolute top-3 right-3 z-10" @click.stop>
      <UDropdownMenu :items="actionItems" :disabled="busy" :content="{ align: 'end', sideOffset: 6 }">
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          icon="i-lucide-more-horizontal"
          class="size-11 min-h-11 rounded-full bg-default/85 backdrop-blur-xs hover:bg-default lg:size-8 lg:min-h-8"
          :disabled="busy"
          :aria-label="'Aktionen für ' + templateName(item)"
        />
      </UDropdownMenu>
    </div>
    <UButton
      color="neutral"
      variant="ghost"
      class="flex h-auto w-full flex-1 flex-col items-stretch justify-start gap-3 rounded-xl p-0 text-left font-normal whitespace-normal hover:bg-transparent"
      :aria-expanded="selected"
      @click="emit('select')"
    >
      <strong
        class="order-2 font-display text-base leading-snug font-bold tracking-tight wrap-anywhere text-foreground"
      >
        {{ templateName(item) }}
      </strong>
      <span
        :class="
          cn(
            'order-1 flex items-start justify-between gap-2',
            selectable && 'pl-11 lg:pl-9',
            hasActions && 'pr-11 lg:pr-9',
          )
        "
      >
        <span :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', accent.chip)">
          <UIcon name="i-lucide-layers" class="size-5" aria-hidden="true" />
        </span>
        <span class="flex flex-wrap justify-end gap-1.5">
          <UBadge
            :color="item.owner_organisation_id ? 'info' : 'neutral'"
            :variant="item.owner_organisation_id ? 'subtle' : 'soft'"
          >
            {{ item.owner_organisation_id ? ownerName || 'Unternehmen' : 'Plattform' }}
          </UBadge>
          <UBadge v-if="item.archived_at" color="neutral" variant="outline">Archiviert</UBadge>
          <UBadge v-if="item.exam_required" color="warning" variant="subtle">Prüfung</UBadge>
        </span>
      </span>
      <span class="order-3 mt-auto flex items-center justify-between gap-2 border-t border-hairline pt-3">
        <span class="text-xs font-medium text-muted">Vorlage öffnen</span>
        <span
          aria-hidden="true"
          class="grid size-9 shrink-0 place-items-center rounded-full bg-primary/15 text-primary transition-colors duration-200 group-hover:bg-primary group-hover:text-primary-foreground"
        >
          <UIcon name="i-lucide-arrow-up-right" class="size-4" />
        </span>
      </span>
    </UButton>
  </li>
</template>
