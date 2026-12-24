<script setup lang="ts">
import { Check, Copy } from 'lucide-vue-next'
import { computed, reactive, ref } from 'vue'
import EmptyHint from '~/components/atoms/EmptyHint.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import JsonPreview from '~/components/atoms/JsonPreview.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import StatusNotice from '~/components/atoms/StatusNotice.vue'
import ApiOperationRow from '~/components/molecules/ApiOperationRow.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import {
  buildApiCurlSnippet,
  buildApiFetchSnippet,
  HTTP_METHODS,
  parseQueryString,
  substitutePathTemplate,
  type ApiOperation,
  type ExplorerExecutionResult,
} from '~/lib/developer-api'
import { deCollator } from '~/lib/format-cache'

const props = withDefaults(
  defineProps<{
    operations: readonly ApiOperation[]
    interactive?: boolean
    busy?: Record<string, boolean | undefined>
    result?: Record<string, ExplorerExecutionResult | undefined>
  }>(),
  {
    interactive: false,
    busy: () => ({}),
    result: () => ({}),
  },
)

const emit = defineEmits<{
  execute: [payload: { operation: ApiOperation; query: Record<string, string>; body: string }]
}>()

const search = ref('')
const selectedTag = ref('')
const selectedMethod = ref('')
const pathFields = reactive<Record<string, Record<string, string>>>({})
const queryFields = reactive<Record<string, Record<string, string>>>({})
const extraQueryDrafts = reactive<Record<string, string>>({})
const bodyDrafts = reactive<Record<string, string>>({})
const localErrors = reactive<Record<string, string>>({})
const copiedState = ref('')

const tags = computed(() =>
  [...new Set(props.operations.map((op) => op.tag))].sort((a, b) => deCollator.compare(a, b)),
)

const availableMethods = computed(() => {
  const present = new Set(props.operations.map((op) => op.method))
  return HTTP_METHODS.filter((method) => present.has(method))
})

const filtered = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return props.operations.filter((op) => {
    if (selectedTag.value && op.tag !== selectedTag.value) return false
    if (selectedMethod.value && op.method !== selectedMethod.value) return false
    if (!term) return true
    return [op.path, op.method, op.tag, op.summary, op.description].some((value) =>
      value.toLocaleLowerCase('de').includes(term),
    )
  })
})

function pathParameters(operation: ApiOperation) {
  return operation.parameters.filter((param) => param.in === 'path')
}

function queryParameters(operation: ApiOperation) {
  return operation.parameters.filter((param) => param.in === 'query')
}

function supportsBody(operation: ApiOperation) {
  return operation.method !== 'get' && operation.method !== 'head' && operation.method !== 'options'
}

function getPathValue(operationId: string, paramName: string) {
  return pathFields[operationId]?.[paramName] ?? ''
}

function setPathValue(operationId: string, paramName: string, value: string | undefined) {
  if (!pathFields[operationId]) pathFields[operationId] = {}
  pathFields[operationId][paramName] = value ?? ''
  localErrors[operationId] = ''
}

function getQueryValue(operationId: string, paramName: string) {
  return queryFields[operationId]?.[paramName] ?? ''
}

function setQueryValue(operationId: string, paramName: string, value: string | undefined) {
  if (!queryFields[operationId]) queryFields[operationId] = {}
  queryFields[operationId][paramName] = value ?? ''
}

function getExtraQuery(operationId: string) {
  return extraQueryDrafts[operationId] ?? ''
}

function setExtraQuery(operationId: string, value: string | undefined) {
  extraQueryDrafts[operationId] = value ?? ''
}

function getBodyDraft(operationId: string) {
  return bodyDrafts[operationId] ?? ''
}

function setBodyDraft(operationId: string, value: string | undefined) {
  bodyDrafts[operationId] = value ?? ''
}

function buildQuery(operation: ApiOperation): Record<string, string> {
  const query: Record<string, string> = {}
  const documented = queryFields[operation.id]
  if (documented) {
    for (const [key, value] of Object.entries(documented)) {
      if (value.trim()) query[key] = value.trim()
    }
  }
  const extra = parseQueryString(extraQueryDrafts[operation.id] ?? '')
  for (const [key, value] of Object.entries(extra)) {
    query[key] = value
  }
  return query
}

function buildRequestUrl(operation: ApiOperation, query: Record<string, string>) {
  const sub = substitutePathTemplate(operation.path, pathFields[operation.id] ?? {})
  const origin = typeof window !== 'undefined' ? window.location.origin : 'https://PORTAL_HOST'
  const searchParams = new URLSearchParams(query)
  const suffix = searchParams.toString()
  return `${origin}/backend${sub.path}${suffix ? `?${suffix}` : ''}`
}

function buildCurl(operation: ApiOperation) {
  return buildApiCurlSnippet(
    buildRequestUrl(operation, buildQuery(operation)),
    operation.method,
    supportsBody(operation) ? (bodyDrafts[operation.id] ?? '') : '',
  )
}

function buildFetch(operation: ApiOperation) {
  return buildApiFetchSnippet(
    buildRequestUrl(operation, buildQuery(operation)),
    operation.method,
    supportsBody(operation) ? (bodyDrafts[operation.id] ?? '') : '',
  )
}

async function copyText(key: string, text: string) {
  try {
    await navigator.clipboard.writeText(text)
    copiedState.value = key
    setTimeout(() => {
      if (copiedState.value === key) copiedState.value = ''
    }, 2000)
  } catch {
    copiedState.value = ''
  }
}

function responseHeaderEntries(entry: ExplorerExecutionResult) {
  return Object.entries(entry.headers).sort(([a], [b]) => a.localeCompare(b))
}

function submit(operation: ApiOperation) {
  localErrors[operation.id] = ''
  const query = buildQuery(operation)
  const body = supportsBody(operation) ? (bodyDrafts[operation.id] ?? '') : ''
  const pParams = pathParameters(operation)
  if (pParams.length) {
    const sub = substitutePathTemplate(operation.path, pathFields[operation.id] ?? {})
    if (sub.missing.length) {
      localErrors[operation.id] = `Pflicht-Pfadparameter fehlen: ${sub.missing.join(', ')}`
      return
    }
    emit('execute', {
      operation: { ...operation, path: sub.path },
      query,
      body,
    })
    return
  }
  emit('execute', {
    operation,
    query,
    body,
  })
}

function resultSummary(entry: ExplorerExecutionResult) {
  if (entry.error) return entry.error
  const base = entry.statusText ? `HTTP ${entry.status} ${entry.statusText}` : `HTTP ${entry.status}`
  return entry.durationMs !== undefined ? `${base} · ${entry.durationMs} ms` : base
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <div class="flex flex-wrap items-end gap-3">
      <SearchField
        v-model="search"
        label="API-Operationen durchsuchen"
        placeholder="Pfad, Methode oder Beschreibung"
        class="w-full sm:min-w-60 sm:flex-1"
      />
      <FieldLabel label="Gruppe" class="w-full sm:w-auto sm:min-w-48">
        <Select v-model="selectedTag" aria-label="API-Gruppe filtern">
          <option value="">Alle Gruppen</option>
          <option v-for="tag in tags" :key="tag" :value="tag">{{ tag }}</option>
        </Select>
      </FieldLabel>
      <FieldLabel label="Methode" class="w-full sm:w-auto sm:min-w-36">
        <Select v-model="selectedMethod" aria-label="HTTP-Methode filtern">
          <option value="">Alle Methoden</option>
          <option v-for="method in availableMethods" :key="method" :value="method">
            {{ method.toUpperCase() }}
          </option>
        </Select>
      </FieldLabel>
    </div>

    <p class="text-xs text-muted-foreground tabular-nums" aria-live="polite">
      {{ filtered.length }} von {{ operations.length }} Operationen
    </p>

    <EmptyHint v-if="!filtered.length" message="Keine passenden API-Operationen gefunden." />

    <div v-else class="grid min-w-0 gap-3">
      <ApiOperationRow v-for="operation in filtered" :key="operation.id" :operation="operation">
        <template v-if="interactive" #try>
          <form class="grid min-w-0 gap-3" @submit.prevent="submit(operation)">
            <h4 class="font-display text-sm font-semibold">Anfrage testen</h4>
            <div v-if="pathParameters(operation).length" class="grid gap-3 sm:grid-cols-2">
              <FieldLabel
                v-for="param in pathParameters(operation)"
                :key="param.name"
                :label="`${param.name} * (Pfad)`"
                :hint="param.description"
              >
                <Input
                  :model-value="getPathValue(operation.id, param.name)"
                  :placeholder="param.name"
                  required
                  @update:model-value="setPathValue(operation.id, param.name, $event)"
                />
              </FieldLabel>
            </div>
            <div v-if="queryParameters(operation).length" class="grid gap-3 sm:grid-cols-2">
              <FieldLabel
                v-for="param in queryParameters(operation)"
                :key="param.name"
                :label="param.required ? `${param.name} *` : param.name"
                :hint="param.description"
              >
                <Input
                  :model-value="getQueryValue(operation.id, param.name)"
                  :placeholder="param.name"
                  @update:model-value="setQueryValue(operation.id, param.name, $event)"
                />
              </FieldLabel>
            </div>
            <FieldLabel v-else label="Query-Parameter" hint="Optional im Format key=value&weitere=wert">
              <Input
                :model-value="getExtraQuery(operation.id)"
                placeholder="limit=10"
                @update:model-value="setExtraQuery(operation.id, $event)"
              />
            </FieldLabel>

            <FieldLabel v-if="supportsBody(operation)" label="JSON-Body" hint="Optionaler JSON-Anfragekörper">
              <Textarea
                :model-value="getBodyDraft(operation.id)"
                placeholder="{}"
                class="font-mono text-xs"
                @update:model-value="setBodyDraft(operation.id, $event)"
              />
            </FieldLabel>

            <StatusNotice v-if="localErrors[operation.id]" tone="destructive" role="alert">
              {{ localErrors[operation.id] }}
            </StatusNotice>

            <div class="flex flex-wrap items-center gap-2">
              <Button type="submit" shape="pill" :disabled="Boolean(busy[operation.id])">
                {{ busy[operation.id] ? 'Wird ausgeführt…' : 'Anfrage senden' }}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="outline"
                shape="pill"
                @click="copyText(`curl:${operation.id}`, buildCurl(operation))"
              >
                <Check v-if="copiedState === `curl:${operation.id}`" class="size-3.5" aria-hidden="true" />
                <Copy v-else class="size-3.5" aria-hidden="true" />
                {{ copiedState === `curl:${operation.id}` ? 'cURL kopiert' : 'cURL kopieren' }}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="outline"
                shape="pill"
                @click="copyText(`fetch:${operation.id}`, buildFetch(operation))"
              >
                <Check v-if="copiedState === `fetch:${operation.id}`" class="size-3.5" aria-hidden="true" />
                <Copy v-else class="size-3.5" aria-hidden="true" />
                {{ copiedState === `fetch:${operation.id}` ? 'fetch kopiert' : 'fetch kopieren' }}
              </Button>
            </div>

            <div v-if="result[operation.id]" class="grid min-w-0 gap-2">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <StatusNotice
                  class="flex-1"
                  :tone="result[operation.id]!.ok ? 'success' : 'destructive'"
                  :role="result[operation.id]!.ok ? 'status' : 'alert'"
                >
                  {{ resultSummary(result[operation.id]!) }}
                </StatusNotice>
                <Button
                  v-if="result[operation.id]!.json !== undefined || result[operation.id]!.text"
                  type="button"
                  size="sm"
                  variant="ghost"
                  shape="pill"
                  @click="
                    copyText(
                      `resp:${operation.id}`,
                      result[operation.id]!.json !== undefined
                        ? JSON.stringify(result[operation.id]!.json, null, 2)
                        : result[operation.id]!.text,
                    )
                  "
                >
                  <Check v-if="copiedState === `resp:${operation.id}`" class="size-3.5" aria-hidden="true" />
                  <Copy v-else class="size-3.5" aria-hidden="true" />
                  {{ copiedState === `resp:${operation.id}` ? 'Antwort kopiert' : 'Antwort kopieren' }}
                </Button>
              </div>
              <div
                v-if="responseHeaderEntries(result[operation.id]!).length"
                class="rounded-md border border-hairline bg-surface-muted/30 p-2.5 text-xs"
              >
                <p class="mb-1 font-medium text-muted-foreground">Antwort-Header (bereinigt)</p>
                <dl class="grid gap-1 font-mono sm:grid-cols-2">
                  <div
                    v-for="[headerKey, headerVal] in responseHeaderEntries(result[operation.id]!)"
                    :key="headerKey"
                    class="flex flex-wrap gap-1 break-all"
                  >
                    <dt class="font-semibold">{{ headerKey }}:</dt>
                    <dd class="text-muted-foreground">{{ headerVal }}</dd>
                  </div>
                </dl>
              </div>
              <JsonPreview
                v-if="result[operation.id]!.json !== undefined"
                label="Antwort (JSON)"
                :value="result[operation.id]!.json"
              />
              <pre
                v-else-if="result[operation.id]!.text"
                tabindex="0"
                aria-label="Antworttext"
                class="max-h-80 min-w-0 overflow-auto rounded-md border border-hairline bg-canvas p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap break-all"
                >{{ result[operation.id]!.text }}</pre>
            </div>
          </form>
        </template>
      </ApiOperationRow>
    </div>
  </section>
</template>
