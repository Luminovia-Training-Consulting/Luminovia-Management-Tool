<script setup lang="ts">
import {
  Archive,
  ArchiveRestore,
  ArrowUpRight,
  Copy,
  Layers,
  MoreHorizontal,
  Pencil,
  Trash2,
} from 'lucide-vue-next'
import { computed, ref } from 'vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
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
const actionItems = computed<MenuActionItem[]>(() => [
  ...(props.editable
    ? [
        { key: 'edit', label: 'Bearbeiten', icon: Pencil, disabled: props.busy } satisfies MenuActionItem,
        { key: 'duplicate', label: 'Duplizieren', icon: Copy, disabled: props.busy } satisfies MenuActionItem,
        {
          key: 'archive',
          label: props.item.archived_at ? 'Wiederherstellen' : 'Archivieren',
          icon: props.item.archived_at ? ArchiveRestore : Archive,
          disabled: props.busy,
          separatorBefore: true,
        } satisfies MenuActionItem,
      ]
    : []),
  ...(props.removable
    ? [
        {
          key: 'delete',
          label: 'Löschen',
          icon: Trash2,
          destructive: true,
          disabled: props.busy,
          separatorBefore: Boolean(props.editable),
        } satisfies MenuActionItem,
      ]
    : []),
])
function onMenuAction(key: string) {
  if (key === 'edit') emit('edit')
  else if (key === 'duplicate') emit('duplicate')
  else if (key === 'archive') emit('toggleArchive')
  else if (key === 'delete') emit('review')
}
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
      <Checkbox
        :model-value="Boolean(checked)"
        :disabled="busy"
        :aria-label="templateName(item) + ' auswählen'"
        class="min-h-8 min-w-8 justify-center gap-0 rounded-lg bg-card/85 p-1 backdrop-blur-xs"
        @update:model-value="onToggle"
      />
    </div>
    <div v-if="hasActions" class="absolute top-3 right-3 z-10" @click.stop>
      <DropdownMenu :items="actionItems" align="end" @select="onMenuAction">
        <template #trigger>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            shape="pill"
            class="size-8 bg-card/85 backdrop-blur-xs hover:bg-card"
            :disabled="busy"
            :aria-label="'Aktionen für ' + templateName(item)"
          >
            <MoreHorizontal class="size-4" aria-hidden="true" />
          </Button>
        </template>
      </DropdownMenu>
    </div>
    <Button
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
          cn('order-1 flex items-start justify-between gap-2', selectable && 'pl-9', hasActions && 'pr-9')
        "
      >
        <span :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', accent.chip)">
          <Layers class="size-5" aria-hidden="true" />
        </span>
        <span class="flex flex-wrap justify-end gap-1.5">
          <Badge :variant="item.owner_organisation_id ? 'info' : 'secondary'">
            {{ item.owner_organisation_id ? ownerName || 'Unternehmen' : 'Plattform' }}
          </Badge>
          <Badge v-if="item.archived_at" variant="outline">Archiviert</Badge>
          <Badge v-if="item.exam_required" variant="warning">Prüfung</Badge>
        </span>
      </span>
      <span class="order-3 mt-auto flex items-center justify-between gap-2 border-t border-hairline pt-3">
        <span class="text-xs font-medium text-muted-foreground">Vorlage öffnen</span>
        <span
          aria-hidden="true"
          class="grid size-9 shrink-0 place-items-center rounded-full bg-primary/15 text-primary transition-colors duration-200 group-hover:bg-primary group-hover:text-primary-foreground"
        >
          <ArrowUpRight class="size-4" />
        </span>
      </span>
    </Button>
  </li>
</template>
