<script setup lang="ts">
import { templateName, type CourseTemplate } from '~/lib/template-library'

defineProps<{
  target?: { targets: CourseTemplate[]; archived: boolean }
  saving: boolean
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="!!target"
    :dismissible="!saving"
    :close="!saving"
    :title="target?.archived ? 'Vorlagen archivieren?' : 'Vorlagen wiederherstellen?'"
    :description="
      target ? `${target.targets.length} ${target.targets.length === 1 ? 'Vorlage' : 'Vorlagen'}` : undefined
    "
    @update:open="!$event && !saving && emit('close')"
  >
    <template #body>
      <div v-if="target" class="grid gap-3 text-sm">
        <p>
          {{
            target.archived
              ? 'Die ausgewählten Vorlagen werden archiviert und aus der aktiven Standardansicht entfernt.'
              : 'Die ausgewählten Vorlagen werden wiederhergestellt und sind erneut aktiv verfügbar.'
          }}
        </p>
        <ul
          class="max-h-48 space-y-1 overflow-y-auto rounded-lg border border-hairline/70 bg-surface-muted/40 p-3 text-xs"
        >
          <li v-for="row in target.targets.slice(0, 10)" :key="row.id" class="truncate">
            {{ templateName(row) }}
          </li>
          <li v-if="target.targets.length > 10" class="text-muted-foreground">
            + {{ target.targets.length - 10 }} weitere
          </li>
        </ul>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton type="button" color="neutral" variant="outline" :disabled="saving" @click="emit('close')"
          >Abbrechen</UButton
        >
        <UButton type="button" color="primary" variant="solid" :disabled="saving" @click="emit('confirm')">
          {{ target?.archived ? 'Archivieren bestätigen' : 'Wiederherstellen bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
