<script setup lang="ts">
import type { OpenApiDocument } from '~/lib/developer-api'

defineProps<{
  doc: OpenApiDocument
  loadedSource: string
}>()
</script>

<template>
  <div v-if="doc.info" class="flex flex-wrap items-baseline justify-between gap-2">
    <div class="min-w-0 space-y-0.5">
      <h2 class="text-lg font-semibold wrap-anywhere">
        {{ doc.info.title || 'OpenAPI-Spezifikation' }}
      </h2>
      <p v-if="doc.info.description" class="text-sm text-muted-foreground wrap-anywhere">
        {{ doc.info.description }}
      </p>
    </div>
    <p class="font-mono text-xs text-muted-foreground">
      {{ doc.info.version ? `v${doc.info.version}` : `OpenAPI ${doc.openapi}` }}
      <span v-if="loadedSource"> · {{ loadedSource }}</span>
    </p>
  </div>
</template>
