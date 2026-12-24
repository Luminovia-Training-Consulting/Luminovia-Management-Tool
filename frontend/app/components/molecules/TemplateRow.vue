<script setup lang="ts">
import { Archive, ArchiveRestore, ArrowUpRight, Copy, Layers, Pencil, Trash2 } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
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
      @click.capture.stop="shiftPressed = $event.shiftKey"
    >
      <Checkbox
        :model-value="Boolean(checked)"
        :disabled="busy"
        :aria-label="templateName(item) + ' auswählen'"
        class="min-h-8 min-w-8 justify-center gap-0 rounded-lg bg-card/85 p-1 backdrop-blur-xs"
        @update:model-value="onToggle"
      />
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
      <span :class="cn('order-1 flex items-start justify-between gap-2', selectable && 'pl-9')">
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
    <div v-if="editable || removable" class="mt-2 flex flex-wrap items-center gap-1.5">
      <Button
        v-if="editable"
        variant="ghost"
        size="sm"
        shape="pill"
        :disabled="busy"
        :aria-label="'Bearbeiten: ' + templateName(item)"
        @click.stop="emit('edit')"
      >
        <Pencil aria-hidden="true" />Bearbeiten
      </Button>
      <Button
        v-if="editable"
        variant="ghost"
        size="sm"
        shape="pill"
        :disabled="busy"
        :aria-label="'Duplizieren: ' + templateName(item)"
        @click.stop="emit('duplicate')"
      >
        <Copy aria-hidden="true" />Duplizieren
      </Button>
      <Button
        v-if="editable"
        variant="ghost"
        size="sm"
        shape="pill"
        :disabled="busy"
        :aria-label="(item.archived_at ? 'Wiederherstellen: ' : 'Archivieren: ') + templateName(item)"
        @click.stop="emit('toggleArchive')"
      >
        <ArchiveRestore v-if="item.archived_at" aria-hidden="true" />
        <Archive v-else aria-hidden="true" />
        {{ item.archived_at ? 'Wiederherstellen' : 'Archivieren' }}
      </Button>
      <Button
        v-if="removable"
        variant="ghost"
        size="sm"
        shape="pill"
        class="text-danger hover:bg-danger/10 hover:text-danger"
        :disabled="busy"
        :aria-label="'Löschen: ' + templateName(item)"
        @click.stop="emit('review')"
      >
        <Trash2 aria-hidden="true" />Löschen
      </Button>
    </div>
  </li>
</template>
