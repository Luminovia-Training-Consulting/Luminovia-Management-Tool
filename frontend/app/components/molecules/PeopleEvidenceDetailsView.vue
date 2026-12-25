<script setup lang="ts">
import type { ProfileDocumentRef } from '~/composables/people/usePersonProfileDocuments'
import type { PersonDetails } from '~/lib/people-details'

defineProps<{
  details: PersonDetails
  fallbackName: string
  hideHeading?: boolean
  hideDocuments?: boolean
  certificates: ProfileDocumentRef[]
  downloading: string
  downloadError: string
}>()

const emit = defineEmits<{
  download: [file: { id: string; current_version_id: string | null }]
}>()
</script>
<template>
  <h3 v-if="!hideHeading" class="font-display font-semibold wrap-anywhere">
    {{ details.display_name || fallbackName }}
  </h3>
  <p v-if="details.bio_de || details.bio_en" class="whitespace-pre-wrap wrap-anywhere">
    {{ details.bio_de || details.bio_en }}
  </p>
  <p v-if="details.teaching_experience" class="whitespace-pre-wrap wrap-anywhere">
    {{ details.teaching_experience }}
  </p>
  <p v-if="details.teaching_minutes !== null" class="tabular-nums">
    Unterrichtszeit {{ details.teaching_minutes.toLocaleString('de') }} Min.
  </p>
  <p v-if="details.languages.length" class="wrap-anywhere">Sprachen · {{ details.languages.join(', ') }}</p>
  <div v-if="details.topics.length" class="flex flex-wrap gap-2">
    <UBadge
      v-for="topic in details.topics"
      :key="topic.id"
      :color="topic.verified ? 'success' : 'neutral'"
      :variant="topic.verified ? 'subtle' : 'outline'"
      class="whitespace-normal wrap-anywhere"
    >
      {{ topic.label_de || topic.label_en }}{{ topic.verified ? ' · bestätigt' : '' }}
    </UBadge>
  </div>
  <template v-if="!hideDocuments">
    <UButton
      v-if="details.cv"
      color="neutral"
      variant="outline"
      icon="i-lucide-download"
      class="justify-self-start rounded-full"
      :disabled="!!downloading"
      @click="emit('download', details.cv)"
    >
      Lebenslauf herunterladen
    </UButton>
    <section v-if="certificates.length" class="grid min-w-0 gap-2">
      <h4 class="font-display font-semibold">Qualifikationsnachweise / Zertifikate</h4>
      <ul class="divide-y divide-hairline rounded-xl border border-hairline bg-elevated px-3">
        <li
          v-for="cert in certificates"
          :key="cert.id"
          class="flex min-w-0 flex-wrap items-center justify-between gap-2 py-2"
        >
          <div class="flex min-w-0 items-center gap-2">
            <UIcon name="i-lucide-file-text" class="size-4 shrink-0 text-muted" aria-hidden="true" />
            <span class="min-w-0 wrap-anywhere">{{ cert.name }}</span>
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
    </section>
    <UAlert
      v-if="downloadError"
      color="error"
      variant="subtle"
      role="alert"
      description="Download fehlgeschlagen. Öffne das Profil erneut."
    />
  </template>
</template>
