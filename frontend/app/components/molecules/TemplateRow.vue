<script setup lang="ts">
import { ChevronRight, Trash2 } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import { templateName, type CourseTemplate } from '~/lib/template-library'
import { cn } from '~/lib/utils'

defineProps<{ item: CourseTemplate; selected: boolean; removable: boolean; busy: boolean }>()
defineEmits<{ select: []; review: [] }>()
</script>

<template>
  <li
    :class="
      cn(
        'flex flex-wrap items-center gap-2 rounded-lg px-1 py-2 transition-colors duration-150 hover:bg-surface-muted/40',
        selected && 'bg-primary/5 ring-1 ring-primary/20',
      )
    "
  >
    <Button
      variant="ghost"
      class="group min-w-40 flex-1 justify-between px-3 text-left whitespace-normal"
      :aria-expanded="selected"
      @click="$emit('select')"
    >
      <span class="grid min-w-0 gap-2">
        <strong class="font-semibold wrap-anywhere">{{ templateName(item) }}</strong>
        <span class="flex flex-wrap gap-1">
          <Badge variant="secondary">{{ item.owner_organisation_id ? 'Unternehmen' : 'Plattform' }}</Badge>
          <Badge v-if="item.archived_at" variant="outline">Archiviert</Badge>
          <Badge v-if="item.exam_required" variant="outline">Prüfung</Badge>
        </span>
      </span>
      <ChevronRight
        class="shrink-0 text-muted-foreground transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-foreground"
        aria-hidden="true"
      />
    </Button>
    <Button
      v-if="removable"
      variant="ghost"
      class="text-danger hover:bg-danger/10 hover:text-danger"
      :disabled="busy"
      :aria-label="'Löschen: ' + templateName(item)"
      @click="$emit('review')"
    >
      <Trash2 aria-hidden="true" />Löschen
    </Button>
  </li>
</template>
