<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue'
import JsonPreview from '~/components/atoms/JsonPreview.vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import {
  buildApiCurlSnippet,
  buildApiFetchSnippet,
  type ApiHttpMethod,
  type ApiOperation,
} from '~/lib/developer-api'

const props = withDefaults(
  defineProps<{
    operation: ApiOperation
    initialOpen?: boolean
    endpointUrl?: string
    curlSnippet?: string
    fetchSnippet?: string
  }>(),
  { initialOpen: false },
)

const open = ref(props.initialOpen)
const copiedKey = ref('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

const resolvedUrl = computed(() => {
  if (props.endpointUrl) return props.endpointUrl
  const origin = typeof window !== 'undefined' ? window.location.origin : 'https://PORTAL_HOST'
  return `${origin}/backend${props.operation.path}`
})
const resolvedCurl = computed(() => {
  if (!open.value) return ''
  return props.curlSnippet ?? buildApiCurlSnippet(resolvedUrl.value, props.operation.method, '')
})
const resolvedFetch = computed(() => {
  if (!open.value) return ''
  return props.fetchSnippet ?? buildApiFetchSnippet(resolvedUrl.value, props.operation.method, '')
})

async function copyText(key: string, text: string) {
  try {
    await navigator.clipboard.writeText(text)
    copiedKey.value = key
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 2000)
  } catch {
    copiedKey.value = ''
  }
}

const disclosureLabel = computed(() =>
  props.operation.summary ? `${props.operation.path} — ${props.operation.summary}` : props.operation.path,
)

const hasResponses = computed(() =>
  Boolean(props.operation.responses && Object.keys(props.operation.responses).length > 0),
)

function methodBadge(method: ApiHttpMethod) {
  if (method === 'get') return { color: 'success' as const, variant: 'soft' as const }
  if (method === 'post') return { color: 'primary' as const, variant: 'soft' as const }
  if (method === 'delete') return { color: 'error' as const, variant: 'soft' as const }
  if (method === 'put' || method === 'patch') return { color: 'neutral' as const, variant: 'soft' as const }
  return { color: 'neutral' as const, variant: 'outline' as const }
}
</script>
<template>
  <PortalDisclosure v-model:open="open" :label="disclosureLabel" class="list-row-virtual">
    <template #icon>
      <UBadge v-bind="methodBadge(operation.method)" class="shrink-0 font-mono uppercase">
        {{ operation.method }}
      </UBadge>
    </template>

    <div v-if="open" class="grid min-w-0 gap-4">
      <dl class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <KeyValue label="Methode" :value="operation.method.toUpperCase()" mono />
        <KeyValue label="Pfad" :value="operation.path" mono />
        <KeyValue label="Gruppe" :value="operation.tag" />
      </dl>

      <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Kopieraktionen">
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :icon="copiedKey === 'path' ? 'i-lucide-check' : 'i-lucide-copy'"
          @click="copyText('path', operation.path)"
        >
          {{ copiedKey === 'path' ? 'Pfad kopiert' : 'Pfad kopieren' }}
        </UButton>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :icon="copiedKey === 'url' ? 'i-lucide-check' : 'i-lucide-copy'"
          @click="copyText('url', resolvedUrl)"
        >
          {{ copiedKey === 'url' ? 'Endpunkt-URL kopiert' : 'Endpunkt-URL kopieren' }}
        </UButton>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :icon="copiedKey === 'curl' ? 'i-lucide-check' : 'i-lucide-copy'"
          @click="copyText('curl', resolvedCurl)"
        >
          {{ copiedKey === 'curl' ? 'cURL kopiert' : 'cURL kopieren' }}
        </UButton>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :icon="copiedKey === 'fetch' ? 'i-lucide-check' : 'i-lucide-copy'"
          @click="copyText('fetch', resolvedFetch)"
        >
          {{ copiedKey === 'fetch' ? 'fetch kopiert' : 'fetch kopieren' }}
        </UButton>
      </div>

      <p v-if="operation.description" class="text-sm text-muted-foreground wrap-anywhere">
        {{ operation.description }}
      </p>

      <section class="grid min-w-0 gap-2">
        <h3 class="text-sm font-semibold">Parameter</h3>
        <div v-if="operation.parameters.length" class="grid gap-2">
          <div
            v-for="param in operation.parameters"
            :key="`${param.in}:${param.name}`"
            class="flex min-w-0 flex-wrap items-start justify-between gap-2 rounded-lg border border-hairline bg-canvas p-3"
          >
            <KeyValue :label="param.in" :value="param.name" mono class="min-w-0 flex-1 wrap-anywhere" />
            <div class="flex flex-wrap items-center gap-1.5">
              <UBadge v-if="param.required" color="error" variant="soft">Pflicht</UBadge>
              <UBadge v-else color="neutral" variant="outline">Optional</UBadge>
            </div>
            <p v-if="param.description" class="w-full text-xs text-muted-foreground wrap-anywhere">
              {{ param.description }}
            </p>
          </div>
        </div>
        <UEmpty
          v-else
          role="status"
          variant="naked"
          size="sm"
          description="Keine Parameter dokumentiert."
          class="items-start p-0 py-1 text-left"
          :ui="{ header: 'max-w-none items-start text-left', description: 'text-left' }"
        />
      </section>

      <section v-if="operation.requestBody !== undefined" class="grid min-w-0 gap-2">
        <h3 class="text-sm font-semibold">Anfragekörper</h3>
        <JsonPreview label="Anfrageformat" :value="operation.requestBody" />
      </section>

      <section class="grid min-w-0 gap-2">
        <h3 class="text-sm font-semibold">Antworten</h3>
        <JsonPreview v-if="hasResponses" label="Antwortformate" :value="operation.responses" />
        <UEmpty
          v-else
          role="status"
          variant="naked"
          size="sm"
          description="Keine Antwortformate dokumentiert."
          class="items-start p-0 py-1 text-left"
          :ui="{ header: 'max-w-none items-start text-left', description: 'text-left' }"
        />
      </section>

      <div v-if="$slots.try" class="min-w-0 border-t border-hairline pt-4">
        <slot name="try" />
      </div>
    </div>
  </PortalDisclosure>
</template>
