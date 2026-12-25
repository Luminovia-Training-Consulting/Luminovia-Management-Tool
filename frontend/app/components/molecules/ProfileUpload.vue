<script setup lang="ts">
import { shallowRef } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { acceptedFiles } from '~/lib/profile-upload'
import { safeRandomUuid } from '~/lib/random-uuid'
defineProps<{ label: string; busy: boolean; disabled: boolean; error: string; notice: string }>()
const emit = defineEmits<{ submit: [file: File, request: string]; edit: [] }>()
const selection = shallowRef<{ file: File; request: string }>()
function pick(file: File) {
  selection.value = { file, request: safeRandomUuid() }
  emit('edit')
}
</script>
<template>
  <div class="grid min-w-0 gap-2 text-sm" :aria-busy="busy">
    <PortalFilePicker
      :label="label + ' auswählen'"
      :accept="acceptedFiles"
      :disabled="disabled"
      @select="pick"
    />
    <p class="text-xs text-muted">PDF, Bild, Text oder Office-Datei bis 100 MiB</p>
    <div v-if="selection && !notice" class="flex flex-wrap items-center gap-2">
      <span class="min-w-0 flex-1 wrap-anywhere">{{ selection.file.name }}</span>
      <UButton
        size="sm"
        :loading="busy"
        :icon="busy ? undefined : 'i-lucide-upload'"
        :disabled="disabled"
        @click="emit('submit', selection.file, selection.request)"
        >{{ busy ? 'Wird geprüft …' : 'Hochladen' }}</UButton
      >
    </div>
    <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
    <p v-if="notice" role="status">{{ notice }}</p>
  </div>
</template>
