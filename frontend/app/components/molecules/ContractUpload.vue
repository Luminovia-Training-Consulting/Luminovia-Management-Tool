<script setup lang="ts">
import { shallowRef, watch } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { safeRandomUuid } from '~/lib/random-uuid'
const props = defineProps<{ busy: boolean; resetKey?: number }>()
defineEmits<{ upload: [file: File, request: string] }>()
const pick = shallowRef<{ file: File; request: string }>()
watch(
  () => props.resetKey,
  () => {
    pick.value = undefined
  },
)
function select(file: File) {
  pick.value = { file, request: safeRandomUuid() }
}
</script>
<template>
  <div class="grid min-w-0 gap-2">
    <PortalFilePicker label="Vertrags-PDF auswählen" accept=".pdf" :disabled="busy" @select="select" />
    <p v-if="pick" class="wrap-anywhere text-sm">{{ pick.file.name }}</p>
    <UButton
      v-if="pick"
      color="neutral"
      variant="outline"
      :disabled="busy"
      @click="$emit('upload', pick.file, pick.request)"
      >PDF hochladen</UButton
    >
  </div>
</template>
