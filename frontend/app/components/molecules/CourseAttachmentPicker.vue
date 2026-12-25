<script setup lang="ts">
import { shallowRef } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { acceptedFiles } from '~/lib/document-upload'
import type { CourseAttachment } from '~/lib/course-attachment'
import { safeRandomUuid } from '~/lib/random-uuid'
defineProps<{ label: string; pdf?: boolean; disabled: boolean }>()
defineEmits<{ upload: [candidate: CourseAttachment] }>()
const candidate = shallowRef<CourseAttachment>()
function choose(file: File) {
  candidate.value = { file, key: safeRandomUuid() }
}
</script>
<template>
  <div class="grid min-w-0 gap-2">
    <PortalFilePicker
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
      <UButton
        v-else
        color="neutral"
        variant="outline"
        :disabled="disabled"
        @click="$emit('upload', candidate)"
        >{{ label }}</UButton
      ></template
    >
  </div>
</template>
