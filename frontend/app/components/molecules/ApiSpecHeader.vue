<script setup lang="ts">
import { Check, Copy } from 'lucide-vue-next'
import { computed, onBeforeUnmount, ref } from 'vue'
import Button from '~/components/ui/Button.vue'
import type { OpenApiDocument } from '~/lib/developer-api'

const props = defineProps<{
  doc: OpenApiDocument
  loadedSource: string
}>()

const copied = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

const baseUrl = computed(() => {
  const configured = props.doc.servers?.[0]?.url?.trim()
  if (configured) return configured
  const origin = typeof window !== 'undefined' ? window.location.origin : ''
  return origin ? `${origin}/backend` : '/backend'
})

async function copyBaseUrl() {
  if (!baseUrl.value) return
  try {
    await navigator.clipboard.writeText(baseUrl.value)
    copied.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copied.value = false
    }, 2000)
  } catch {
    copied.value = false
  }
}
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
    <div class="flex flex-wrap items-center gap-2">
      <p class="font-mono text-xs text-muted-foreground">
        {{ doc.info.version ? `v${doc.info.version}` : `OpenAPI ${doc.openapi}` }}
        <span v-if="loadedSource"> · {{ loadedSource }}</span>
      </p>
      <Button v-if="baseUrl" type="button" size="sm" variant="outline" shape="pill" @click="copyBaseUrl">
        <Check v-if="copied" class="size-3.5" aria-hidden="true" />
        <Copy v-else class="size-3.5" aria-hidden="true" />
        {{ copied ? 'Basis-URL kopiert' : 'Basis-URL kopieren' }}
      </Button>
    </div>
  </div>
</template>
