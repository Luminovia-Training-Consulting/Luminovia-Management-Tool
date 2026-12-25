<script setup lang="ts">
import { computed, ref, watch } from 'vue'

const props = withDefaults(
  defineProps<{
    src: string | null | undefined
    title?: string
    downloadLabel?: string
    fallbackMessage?: string
    heightClass?: string
    sandbox?: string
  }>(),
  {
    title: 'PDF-Vorschau',
    downloadLabel: 'PDF herunterladen',
    fallbackMessage:
      'Die eingebettete PDF-Vorschau ist in diesem Browser nicht verfügbar oder konnte nicht geladen werden.',
    heightClass: 'h-[70vh] min-h-[24rem]',
    sandbox: undefined,
  },
)

const emit = defineEmits<{
  download: []
}>()

const viewerFailed = ref(false)

watch(
  () => props.src,
  () => {
    viewerFailed.value = false
  },
)

const pdfViewerSupported = computed(() => {
  if (typeof navigator === 'undefined') return true
  return navigator.pdfViewerEnabled !== false
})

const canEmbed = computed(() => Boolean(props.src) && pdfViewerSupported.value && !viewerFailed.value)

function onEmbedError(): void {
  viewerFailed.value = true
}
</script>

<template>
  <div class="flex flex-col gap-3 rounded-lg border border-default bg-default p-2 print:border-0 print:p-0">
    <div
      v-if="canEmbed && src"
      class="relative w-full overflow-hidden rounded-md border border-default bg-elevated print:border-0"
    >
      <iframe
        :src="src"
        :title="title"
        :sandbox="sandbox"
        class="w-full border-0 print:h-auto print:min-h-0"
        :class="heightClass"
        @error="onEmbedError"
      />
    </div>
    <div
      v-else
      class="flex flex-col items-start gap-3 rounded-md border border-default bg-elevated p-4 text-sm text-muted print:hidden"
    >
      <p>{{ fallbackMessage }}</p>
      <UButton
        v-if="src"
        type="button"
        color="primary"
        variant="solid"
        size="sm"
        icon="i-lucide-download"
        @click="emit('download')"
      >
        {{ downloadLabel }}
      </UButton>
    </div>
    <div v-if="canEmbed && src" class="flex items-center justify-end gap-2 print:hidden">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        @click="emit('download')"
      >
        {{ downloadLabel }}
      </UButton>
    </div>
  </div>
</template>
