<script setup lang="ts">
import { shallowRef } from 'vue'
import { acceptedFiles } from '~/lib/document-upload'
import type { CourseAttachment } from '~/lib/course-attachment'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
defineProps<{ label: string; pdf?: boolean; disabled: boolean }>()
defineEmits<{ upload: [candidate: CourseAttachment] }>()
const candidate = shallowRef<CourseAttachment>()
function choose(file: File) {
  candidate.value = { file, key: crypto.randomUUID() }
}
</script>
<template>
  <div class="grid min-w-0 gap-2">
    <FilePicker
      :disabled="disabled"
      :label="label"
      :accept="pdf ? '.pdf,application/pdf' : acceptedFiles"
      @select="choose"
    />
    <template v-if="candidate"
      ><p class="wrap-anywhere">{{ candidate.file.name }}</p>
      <p
        v-if="
          pdf &&
          (candidate.file.type !== 'application/pdf' || !candidate.file.name.toLowerCase().endsWith('.pdf'))
        "
        class="text-danger"
        role="alert"
      >
        Bitte eine PDF-Datei auswählen.
      </p>
      <Button v-else variant="outline" :disabled="disabled" @click="$emit('upload', candidate)">{{
        label
      }}</Button></template
    >
  </div>
</template>
