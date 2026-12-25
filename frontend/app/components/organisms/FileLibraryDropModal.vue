<script setup lang="ts">
import type { FileDropKind } from '~/composables/files/useFileLibraryPanel'
import { fileSize } from '~/lib/files'
import type { PortalSelectItem } from '~/lib/select-items'

defineProps<{
  dropQueue: readonly File[]
  dropKind: FileDropKind
  dropFolder: string
  dropKindItems: readonly PortalSelectItem[]
  batchActive: boolean
}>()

const emit = defineEmits<{
  close: []
  'update:dropKind': [value: unknown]
  'update:dropFolder': [value: string]
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="dropQueue.length > 0"
    title="Abgelegte Dateien hochladen?"
    :description="`${dropQueue.length} Datei(en) als persönliches Dokument hochladen.`"
    @update:open="(value: boolean) => !value && emit('close')"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <UFormField label="Kategorie" name="drop-kind">
          <USelect
            :model-value="dropKind"
            :items="[...dropKindItems]"
            value-key="value"
            label-key="label"
            aria-label="Kategorie wählen"
            :disabled="batchActive"
            class="w-full"
            @update:model-value="emit('update:dropKind', $event)"
          />
        </UFormField>
        <UFormField label="Ordner (optional)" name="drop-folder">
          <UInput
            :model-value="dropFolder"
            maxlength="80"
            placeholder="z. B. Kursunterlagen"
            :disabled="batchActive"
            class="w-full"
            @update:model-value="emit('update:dropFolder', String($event ?? ''))"
          />
        </UFormField>
        <p v-if="dropKind === 'contract' || dropKind === 'invoice'" class="text-xs text-muted">
          Hinweis: Für Verträge und Rechnungen sind nur PDF-Dateien zulässig.
        </p>
        <ul class="grid gap-1 text-sm">
          <li v-for="file in dropQueue" :key="file.name + file.size" class="wrap-anywhere">
            {{ file.name }} ({{ fileSize(file.size) }})
          </li>
        </ul>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" @click="emit('close')">Abbrechen</UButton>
        <UButton color="primary" variant="solid" :disabled="batchActive" @click="emit('confirm')"
          >Hochladen</UButton
        >
      </div>
    </template>
  </UModal>
</template>
