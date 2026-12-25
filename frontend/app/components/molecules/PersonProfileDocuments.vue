<script setup lang="ts">
import type { ProfileDocumentRef } from '~/composables/people/usePersonProfileDocuments'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  cv: ProfileDocumentRef | null | undefined
  certificates: ProfileDocumentRef[]
  downloading: string
  downloadError: string
}>()

const emit = defineEmits<{
  download: [file: { id: string; current_version_id: string }]
}>()
</script>
<template>
  <div class="grid min-w-0 gap-4 md:grid-cols-2">
    <UCard
      :class="portalCardClass({ accent: 'mint' })"
      :ui="{ body: 'grid min-w-0 content-start gap-3 p-5' }"
    >
      <h3 class="font-display font-semibold">Lebenslauf</h3>
      <div v-if="cv" class="flex min-w-0 flex-wrap items-center justify-between gap-3">
        <div class="flex min-w-0 items-center gap-2">
          <UIcon name="i-lucide-file-text" class="size-4 shrink-0 text-muted" aria-hidden="true" />
          <span class="min-w-0 wrap-anywhere text-sm">{{ cv.name }}</span>
        </div>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="min-h-11 lg:min-h-9 rounded-full"
          :disabled="!!downloading"
          @click="emit('download', cv)"
        >
          Lebenslauf herunterladen
        </UButton>
      </div>
      <p v-else class="text-sm text-muted">Kein Lebenslauf hinterlegt.</p>
    </UCard>
    <UCard
      :class="portalCardClass({ accent: 'mint' })"
      :ui="{ body: 'grid min-w-0 content-start gap-3 p-5' }"
    >
      <h3 class="font-display font-semibold">Qualifikationsnachweise / Zertifikate</h3>
      <ul v-if="certificates.length" class="divide-y divide-hairline">
        <li
          v-for="cert in certificates"
          :key="cert.id"
          class="flex min-w-0 flex-wrap items-center justify-between gap-3 py-2 first:pt-0 last:pb-0"
        >
          <div class="flex min-w-0 items-center gap-2">
            <UIcon name="i-lucide-file-text" class="size-4 shrink-0 text-muted" aria-hidden="true" />
            <span class="min-w-0 wrap-anywhere text-sm">{{ cert.name }}</span>
          </div>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="min-h-11 lg:min-h-9 rounded-full"
            :aria-label="cert.name + ' herunterladen'"
            :disabled="!!downloading"
            @click="emit('download', cert)"
          >
            Herunterladen
          </UButton>
        </li>
      </ul>
      <p v-else class="text-sm text-muted">Keine Zertifikate hinterlegt.</p>
    </UCard>
    <UAlert
      v-if="downloadError"
      color="error"
      variant="subtle"
      role="alert"
      description="Download fehlgeschlagen. Öffne das Profil erneut."
      class="md:col-span-2"
    />
  </div>
</template>
