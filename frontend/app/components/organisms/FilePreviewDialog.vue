<script setup lang="ts">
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
  <UModal
    :open="open"
    :title="item.original_name"
    :description="`${kinds[item.kind as keyof typeof kinds] ?? item.kind} · ${scopes[item.scope]} · ${fileSize(item.size_bytes)} · ${item.mime_type}`"
    :ui="{
      content: 'max-h-[min(92dvh,56rem)] w-[min(72rem,calc(100%-2rem))] max-w-6xl',
      body: 'min-h-0 flex-1 overflow-y-auto',
    }"
    @update:open="emit('update:open', $event)"
  >
    <template #close="{ ui }">
      <UButton
        type="button"
        icon="i-lucide-x"
        color="neutral"
        variant="ghost"
        square
        aria-label="Schließen"
        :class="ui.close({ class: 'rounded-full' })"
      />
    </template>
    <template #body>
      <div class="grid min-w-0 gap-4">
        <UAlert v-if="error" color="error" variant="soft" role="alert" :description="error" />
        <UAlert v-if="message" color="info" variant="soft" role="status" :description="message" />
        <div
          v-if="image"
          class="flex justify-center rounded-xl border border-hairline bg-surface-muted/40 p-3"
        >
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
    </template>
    <template #footer>
      <div class="flex flex-wrap items-center justify-end gap-2">
        <UButton
          v-if="transferable"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          :disabled="busy"
          @click="emit('download')"
        >
          Herunterladen
        </UButton>
        <UButton @click="emit('update:open', false)">Schließen</UButton>
      </div>
    </template>
  </UModal>
</template>
