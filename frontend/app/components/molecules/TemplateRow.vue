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
  <li :class="cn('flex flex-wrap items-center gap-2 rounded-lg py-2', selected && 'bg-primary/5')">
    <Button
      variant="ghost"
      class="min-w-40 flex-1 justify-between px-3 text-left whitespace-normal"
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
      <ChevronRight class="shrink-0 text-muted-foreground" aria-hidden="true" />
    </Button>
    <Button
      v-if="removable"
      variant="ghost"
      class="text-danger hover:text-danger"
      :disabled="busy"
      :aria-label="'Löschen: ' + templateName(item)"
      @click="$emit('review')"
    >
      <Trash2 aria-hidden="true" />Löschen
    </Button>
  </li>
</template>
