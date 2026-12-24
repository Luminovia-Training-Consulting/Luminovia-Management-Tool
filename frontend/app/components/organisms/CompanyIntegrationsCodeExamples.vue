<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'

defineProps<{
  curlSnippet: string
  hmacSnippet: string
  copiedSnippet: string
}>()

const emit = defineEmits<{
  copy: [kind: string, text: string]
}>()
</script>

<template>
  <PortalDisclosure label="Integrations-Codebeispiele (cURL &amp; HMAC-SHA256)">
    <div class="grid gap-3 pt-2 text-xs">
      <div class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/30 p-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="font-medium">API-Beispiel (cURL)</span>
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            :icon="copiedSnippet === 'curl' ? 'i-lucide-check' : 'i-lucide-copy'"
            class="rounded-full"
            @click="emit('copy', 'curl', curlSnippet)"
          >
            {{ copiedSnippet === 'curl' ? 'Kopiert' : 'cURL kopieren' }}
          </UButton>
        </div>
        <pre class="overflow-x-auto font-mono break-all whitespace-pre-wrap">{{ curlSnippet }}</pre>
      </div>
      <div class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/30 p-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="font-medium">Webhook-Signaturprüfung (HMAC-SHA256, Node.js)</span>
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            :icon="copiedSnippet === 'hmac' ? 'i-lucide-check' : 'i-lucide-copy'"
            class="rounded-full"
            @click="emit('copy', 'hmac', hmacSnippet)"
          >
            {{ copiedSnippet === 'hmac' ? 'Kopiert' : 'Snippet kopieren' }}
          </UButton>
        </div>
        <pre class="overflow-x-auto font-mono whitespace-pre-wrap">{{ hmacSnippet }}</pre>
      </div>
    </div>
  </PortalDisclosure>
</template>
