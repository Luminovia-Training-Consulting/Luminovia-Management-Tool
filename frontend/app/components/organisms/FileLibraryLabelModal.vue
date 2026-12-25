<script setup lang="ts">
import type { FileTagMode } from '~/composables/files/useFileLibraryPanel'

defineProps<{
  open: boolean
  labelableCount: number
  applyFolder: boolean
  applyTags: boolean
  tagMode: FileTagMode
  bulkFolder: string
  bulkTags: string
  batchActive: boolean
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  'update:applyFolder': [value: boolean]
  'update:applyTags': [value: boolean]
  'update:tagMode': [value: FileTagMode]
  folderInput: [value: string]
  tagsInput: [value: string]
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="open"
    title="Ordner und Tags zuweisen"
    :description="labelableCount + ' ausgewählte Datei(en) werden aktualisiert.'"
    @update:open="emit('update:open', $event)"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <UCheckbox
          :model-value="applyFolder"
          label="Ordner aktualisieren"
          :disabled="batchActive"
          @update:model-value="emit('update:applyFolder', $event === true)"
        />
        <label class="grid gap-1 font-medium">
          Ordner (leer zum Entfernen)
          <UInput
            :model-value="bulkFolder"
            maxlength="80"
            :disabled="batchActive"
            class="w-full"
            @update:model-value="emit('folderInput', String($event ?? ''))"
          />
        </label>
        <UCheckbox
          :model-value="applyTags"
          label="Tags aktualisieren"
          :disabled="batchActive"
          @update:model-value="emit('update:applyTags', $event === true)"
        />
        <div v-if="applyTags" class="flex flex-wrap gap-2" role="group" aria-label="Tag-Modus">
          <UButton
            type="button"
            size="sm"
            :color="tagMode === 'replace' ? 'primary' : 'neutral'"
            :variant="tagMode === 'replace' ? 'solid' : 'outline'"
            class="rounded-full"
            :disabled="batchActive"
            @click="emit('update:tagMode', 'replace')"
          >
            Ersetzen
          </UButton>
          <UButton
            type="button"
            size="sm"
            :color="tagMode === 'merge' ? 'primary' : 'neutral'"
            :variant="tagMode === 'merge' ? 'solid' : 'outline'"
            class="rounded-full"
            :disabled="batchActive"
            @click="emit('update:tagMode', 'merge')"
          >
            Hinzufügen (Zusammenführen)
          </UButton>
        </div>
        <label class="grid gap-1 font-medium">
          Tags (einer pro Zeile{{ tagMode === 'replace' ? ', leer zum Entfernen' : '' }})
          <UTextarea
            :model-value="bulkTags"
            :rows="4"
            :disabled="batchActive"
            class="w-full"
            @update:model-value="emit('tagsInput', String($event ?? ''))"
          />
        </label>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="batchActive" @click="emit('update:open', false)"
          >Abbrechen</UButton
        >
        <UButton
          color="primary"
          variant="solid"
          :disabled="batchActive || (!applyFolder && !applyTags) || !labelableCount"
          @click="emit('confirm')"
        >
          Speichern
        </UButton>
      </div>
    </template>
  </UModal>
</template>
