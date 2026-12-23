<script setup lang="ts">
import { ArrowUpRight, Layers, Trash2 } from 'lucide-vue-next'
import { computed } from 'vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { templateName, type CourseTemplate } from '~/lib/template-library'
import { cn } from '~/lib/utils'

const props = defineProps<{
  item: CourseTemplate
  selected: boolean
  removable: boolean
  busy: boolean
  ownerName?: string
}>()
defineEmits<{ select: []; review: [] }>()
const accent = computed(() => featureAccent(props.item.id))
</script>

<template>
  <li
    :class="
      cn(
        'list-row-virtual group flex h-full min-w-0 flex-col rounded-2xl border border-hairline/90 p-5 shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:shadow-md motion-reduce:hover:translate-y-0',
        accentCardClass(accent),
        selected && 'ring-2 ring-primary/45',
      )
    "
  >
    <Button
      variant="ghost"
      class="flex h-auto w-full flex-1 flex-col items-stretch justify-start gap-3 rounded-xl p-0 text-left font-normal whitespace-normal hover:bg-transparent"
      :aria-expanded="selected"
      @click="$emit('select')"
    >
      <strong
        class="order-2 font-display text-base leading-snug font-bold tracking-tight wrap-anywhere text-foreground"
      >
        {{ templateName(item) }}
      </strong>
      <span class="order-1 flex items-start justify-between gap-2">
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
    <Button
      v-if="removable"
      variant="ghost"
      size="sm"
      shape="pill"
      class="mt-2 self-start text-danger hover:bg-danger/10 hover:text-danger"
      :disabled="busy"
      :aria-label="'Löschen: ' + templateName(item)"
      @click="$emit('review')"
    >
      <Trash2 aria-hidden="true" />Löschen
    </Button>
  </li>
</template>
