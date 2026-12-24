<script setup lang="ts">
import { Download } from 'lucide-vue-next'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import { fileSize, kinds, scopes, type LibraryFile } from '~/lib/files'

defineProps<{
  open: boolean
  item: LibraryFile
  image?: string
  previewUrl?: string
  text?: string
  error?: string
  message?: string
  busy?: boolean
  transferable?: boolean
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  download: []
}>()
</script>

<template>
  <Dialog
    :open="open"
    :title="item.original_name"
    :description="`${kinds[item.kind as keyof typeof kinds] ?? item.kind} · ${scopes[item.scope]} · ${fileSize(item.size_bytes)} · ${item.mime_type}`"
    class="max-h-[min(92dvh,56rem)] w-[min(72rem,calc(100%-2rem))]"
    @update:open="emit('update:open', $event)"
  >
    <div class="grid min-w-0 gap-4">
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
      <Alert v-if="message" tone="info">{{ message }}</Alert>
      <div v-if="image" class="flex justify-center rounded-xl border border-hairline bg-surface-muted/40 p-3">
        <img
          :src="image"
          :alt="item.original_name"
          class="max-h-[70dvh] max-w-full rounded-md object-contain"
        />
      </div>
      <!-- Omit sandbox because browsers disable their native PDF viewer inside sandboxed iframes; only verified %PDF- blobs reach this frame. -->
      <iframe
        v-else-if="previewUrl"
        :src="previewUrl"
        :title="item.original_name"
        referrerpolicy="no-referrer"
        class="h-[72dvh] w-full rounded-xl border border-hairline bg-card"
      />
      <pre
        v-else-if="text !== undefined"
        class="max-h-[70dvh] overflow-auto rounded-xl border border-hairline bg-surface-muted/40 p-4 font-mono text-xs leading-relaxed whitespace-pre-wrap wrap-anywhere"
        >{{ text }}</pre>
      <p v-else-if="busy" role="status" class="py-12 text-center text-sm text-muted-foreground">
        Vorschau wird geladen …
      </p>
    </div>
    <template #footer>
      <div class="flex flex-wrap items-center justify-end gap-2">
        <Button v-if="transferable" variant="outline" :disabled="busy" @click="emit('download')">
          <Download aria-hidden="true" />Herunterladen
        </Button>
        <Button @click="emit('update:open', false)">Schließen</Button>
      </div>
    </template>
  </Dialog>
</template>
