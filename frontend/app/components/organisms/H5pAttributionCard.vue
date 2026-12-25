<script setup lang="ts">
import { computed } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import type { H5pAttribution } from '~/lib/h5p-import-schema'

defineOptions({ name: 'H5pAttributionCard' })

const props = withDefaults(
  defineProps<{
    credits: H5pAttribution
    questionSource?: boolean
  }>(),
  { questionSource: false },
)

const licences = {
  'CC0-1.0': { label: 'CC0 1.0', url: 'https://creativecommons.org/publicdomain/zero/1.0/' },
  'CC-BY-4.0': { label: 'CC BY 4.0', url: 'https://creativecommons.org/licenses/by/4.0/' },
} as const

const license = computed(() => licences[props.credits.license])
const authorNames = computed(() => props.credits.authors.map((author) => author.name).join(', '))
const summaryLabel = computed(
  () => `${props.questionSource ? 'Quellenangabe der Frage' : 'H5P-Quellenangabe'} · ${license.value.label}`,
)
</script>

<template>
  <PortalDisclosure
    :label="summaryLabel"
    trigger-class="py-2 text-xs font-medium"
    content-class="p-3 text-xs"
  >
    <div class="grid gap-2">
      <p class="whitespace-pre-wrap font-medium text-default">{{ credits.title }}</p>
      <p v-if="authorNames" class="whitespace-pre-wrap text-muted">{{ authorNames }}</p>
      <div class="flex flex-wrap gap-3">
        <a
          :href="license.url"
          target="_blank"
          rel="noopener noreferrer"
          class="text-primary underline underline-offset-2"
        >
          {{ license.label }}
        </a>
        <a
          v-if="credits.source_url"
          :href="credits.source_url"
          target="_blank"
          rel="noopener noreferrer"
          class="text-primary underline underline-offset-2"
        >
          Originalquelle
        </a>
      </div>
      <p v-if="credits.license_notice" class="whitespace-pre-wrap text-muted">
        {{ credits.license_notice }}
      </p>
      <ul v-if="credits.changes.length" class="list-disc space-y-1 ps-5 text-muted">
        <li v-for="(change, index) in credits.changes" :key="index" class="whitespace-pre-wrap">
          {{ change.date }} · {{ change.author }} · {{ change.log }}
        </li>
      </ul>
      <H5pAttributionCard v-if="credits.subcontent" :credits="credits.subcontent" question-source />
      <p class="text-muted">In eine native Luminovia-Wissenscheck-Frage konvertiert.</p>
    </div>
  </PortalDisclosure>
</template>
