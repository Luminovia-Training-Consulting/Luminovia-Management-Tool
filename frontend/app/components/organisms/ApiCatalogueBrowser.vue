<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import JsonPreview from '~/components/atoms/JsonPreview.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ApiOperationRow from '~/components/molecules/ApiOperationRow.vue'
import {
  buildApiCurlSnippet,
  buildApiFetchSnippet,
  HTTP_METHODS,
  parseQueryString,
  resolveOpenApiBaseUrl,
  substitutePathTemplate,
  type ApiOperation,
  type ExplorerExecutionResult,
  type OpenApiDocument,
} from '~/lib/developer-api'
import { deCollator } from '~/lib/format-cache'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

const props = withDefaults(
  defineProps<{
    operations: readonly ApiOperation[]
    baseUrl?: string
    servers?: OpenApiDocument['servers']
    interactive?: boolean
    busy?: Record<string, boolean | undefined>
    result?: Record<string, ExplorerExecutionResult | undefined>
  }>(),
  {
    baseUrl: '',
    servers: undefined,
    interactive: false,
    busy: () => ({}),
    result: () => ({}),
  },
)

const emit = defineEmits<{
  execute: [payload: { operation: ApiOperation; query: Record<string, string>; body: string }]
}>()

const resolvedBaseUrl = computed(() => {
  const browserOrigin = typeof window !== 'undefined' ? window.location.origin : 'https://PORTAL_HOST'
  return resolveOpenApiBaseUrl({ servers: props.servers }, props.baseUrl, browserOrigin)
})

const PAGE_SIZE = 40
const visibleLimit = ref(PAGE_SIZE)
const search = ref('')
const selectedTag = ref('')
const selectedMethod = ref('')
const pathFields = reactive<Record<string, Record<string, string>>>({})
const queryFields = reactive<Record<string, Record<string, string>>>({})
const extraQueryDrafts = reactive<Record<string, string>>({})
const bodyDrafts = reactive<Record<string, string>>({})
const localErrors = reactive<Record<string, string>>({})
const copiedState = ref('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

watch([search, selectedTag, selectedMethod], () => {
  visibleLimit.value = PAGE_SIZE
})

const hasActiveFilters = computed(
  () => Boolean(search.value.trim()) || Boolean(selectedTag.value) || Boolean(selectedMethod.value),
)

function resetFilters() {
  search.value = ''
  selectedTag.value = ''
  selectedMethod.value = ''
  visibleLimit.value = PAGE_SIZE
}

const tags = computed(() =>
  [...new Set(props.operations.map((op) => op.tag))].sort((a, b) => deCollator.compare(a, b)),
)

const tagItems = computed(() => [
  selectItem('Alle Gruppen', ''),
  ...tags.value.map((tag) => selectItem(tag, tag)),
])

const availableMethods = computed(() => {
  const present = new Set(props.operations.map((op) => op.method))
  return HTTP_METHODS.filter((method) => present.has(method))
})

const methodItems = computed(() => [
  selectItem('Alle Methoden', ''),
  ...availableMethods.value.map((method) => selectItem(method.toUpperCase(), method)),
])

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

const visibleOperations = computed(() => filtered.value.slice(0, visibleLimit.value))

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

function isNullSchema(candidate: unknown): boolean {
  if (!candidate || typeof candidate !== 'object') return false
  return (candidate as Record<string, unknown>).type === 'null'
}

function buildSchemaSample(schema: unknown, depth = 0): unknown {
  if (!schema || typeof schema !== 'object' || depth > 3) return null
  const record = schema as Record<string, unknown>
  if ('example' in record && record.example !== undefined) return record.example
  if ('const' in record && record.const !== undefined) return record.const
  if (Array.isArray(record.enum) && record.enum.length) return record.enum[0]
  const union = Array.isArray(record.oneOf)
    ? record.oneOf
    : Array.isArray(record.anyOf)
      ? record.anyOf
      : undefined
  if (union && union.length) {
    const nonNull = union.find((branch) => !isNullSchema(branch))
    if (nonNull !== undefined) return buildSchemaSample(nonNull, depth)
    return null
  }
  const primaryType = Array.isArray(record.type) ? record.type.find((item) => item !== 'null') : record.type
  if (primaryType === 'object' || (record.properties && typeof record.properties === 'object')) {
    const out: Record<string, unknown> = {}
    const propsObj =
      record.properties && typeof record.properties === 'object'
        ? (record.properties as Record<string, unknown>)
        : {}
    for (const [key, propSchema] of Object.entries(propsObj)) {
      out[key] = buildSchemaSample(propSchema, depth + 1)
    }
    return out
  }
  if (primaryType === 'array') return [buildSchemaSample(record.items, depth + 1)]
  if (primaryType === 'integer' || primaryType === 'number') return 0
  if (primaryType === 'boolean') return false
  if (primaryType === 'string') return ''
  return null
}

function generateBodySample(operation: ApiOperation) {
  let sample: unknown = {}
  const body = operation.requestBody
  if (body && typeof body === 'object') {
    const content = (body as Record<string, unknown>).content
    if (content && typeof content === 'object') {
      const jsonMedia = (content as Record<string, unknown>)['application/json']
      if (jsonMedia && typeof jsonMedia === 'object') {
        const mediaRecord = jsonMedia as Record<string, unknown>
        if ('example' in mediaRecord && mediaRecord.example !== undefined) {
          sample = mediaRecord.example
        } else if (mediaRecord.schema) {
          sample = buildSchemaSample(mediaRecord.schema) ?? {}
        }
      }
    }
  }
  bodyDrafts[operation.id] = JSON.stringify(sample, null, 2)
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
  const searchParams = new URLSearchParams(query)
  const suffix = searchParams.toString()
  return `${resolvedBaseUrl.value}${sub.path}${suffix ? `?${suffix}` : ''}`
}

const operationSnippets = computed(() => {
  const map = new Map<string, { url: string; curl: string; fetch: string }>()
  for (const operation of visibleOperations.value) {
    const url = buildRequestUrl(operation, buildQuery(operation))
    const body = supportsBody(operation) ? (bodyDrafts[operation.id] ?? '') : ''
    map.set(operation.id, {
      url,
      curl: buildApiCurlSnippet(url, operation.method, body),
      fetch: buildApiFetchSnippet(url, operation.method, body),
    })
  }
  return map
})

async function copyText(key: string, text: string) {
  try {
    await navigator.clipboard.writeText(text)
    copiedState.value = key
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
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
        <USelect
          :model-value="toSelectValue(selectedTag)"
          :items="tagItems"
          value-key="value"
          label-key="label"
          class="w-full"
          aria-label="API-Gruppe filtern"
          @update:model-value="selectedTag = fromSelectValue($event)"
        />
      </FieldLabel>
      <FieldLabel label="Methode" class="w-full sm:w-auto sm:min-w-36">
        <USelect
          :model-value="toSelectValue(selectedMethod)"
          :items="methodItems"
          value-key="value"
          label-key="label"
          class="w-full"
          aria-label="HTTP-Methode filtern"
          @update:model-value="selectedMethod = fromSelectValue($event)"
        />
      </FieldLabel>
      <UButton
        v-if="hasActiveFilters"
        type="button"
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        @click="resetFilters"
      >
        Filter zurücksetzen
      </UButton>
    </div>

    <p class="text-xs text-muted-foreground tabular-nums" aria-live="polite">
      <template v-if="visibleOperations.length === filtered.length">
        {{ filtered.length }} von {{ operations.length }} Operationen
      </template>
      <template v-else>
        {{ visibleOperations.length }} von {{ filtered.length }} Operationen angezeigt ({{
          operations.length
        }}
        gesamt)
      </template>
    </p>

    <UEmpty v-if="!filtered.length" description="Keine passenden API-Operationen gefunden." role="status" />

    <div v-else class="grid min-w-0 gap-3">
      <ApiOperationRow
        v-for="operation in visibleOperations"
        :key="operation.id"
        :operation="operation"
        :endpoint-url="operationSnippets.get(operation.id)?.url ?? ''"
        :curl-snippet="operationSnippets.get(operation.id)?.curl ?? ''"
        :fetch-snippet="operationSnippets.get(operation.id)?.fetch ?? ''"
      >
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
                <UInput
                  :model-value="getPathValue(operation.id, param.name)"
                  :placeholder="param.name"
                  required
                  @update:model-value="setPathValue(operation.id, param.name, String($event ?? ''))"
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
                <UInput
                  :model-value="getQueryValue(operation.id, param.name)"
                  :placeholder="param.name"
                  @update:model-value="setQueryValue(operation.id, param.name, String($event ?? ''))"
                />
              </FieldLabel>
            </div>
            <FieldLabel v-else label="Query-Parameter" hint="Optional im Format key=value&weitere=wert">
              <UInput
                :model-value="getExtraQuery(operation.id)"
                placeholder="limit=10"
                @update:model-value="setExtraQuery(operation.id, String($event ?? ''))"
              />
            </FieldLabel>

            <div v-if="supportsBody(operation)" class="grid gap-1.5">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="text-sm font-medium">JSON-Body</span>
                <UButton
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="ghost"
                  class="rounded-full"
                  @click="generateBodySample(operation)"
                >
                  Beispiel generieren
                </UButton>
              </div>
              <UTextarea
                :model-value="getBodyDraft(operation.id)"
                placeholder="{}"
                aria-label="JSON-Body"
                class="font-mono text-xs"
                @update:model-value="setBodyDraft(operation.id, String($event ?? ''))"
              />
            </div>

            <UAlert
              v-if="localErrors[operation.id]"
              color="error"
              variant="subtle"
              role="alert"
              :description="localErrors[operation.id]"
            />

            <div class="flex flex-wrap items-center gap-2">
              <UButton
                type="submit"
                color="primary"
                variant="solid"
                class="rounded-full"
                :disabled="Boolean(busy[operation.id])"
              >
                {{ busy[operation.id] ? 'Wird ausgeführt…' : 'Anfrage senden' }}
              </UButton>
            </div>

            <div v-if="result[operation.id]" class="grid min-w-0 gap-2">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <UAlert
                  class="flex-1"
                  :color="result[operation.id]!.ok ? 'success' : 'error'"
                  variant="subtle"
                  :role="result[operation.id]!.ok ? 'status' : 'alert'"
                  :description="resultSummary(result[operation.id]!)"
                />
                <UButton
                  v-if="result[operation.id]!.json !== undefined || result[operation.id]!.text"
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="ghost"
                  class="rounded-full"
                  :icon="copiedState === `resp:${operation.id}` ? 'i-lucide-check' : 'i-lucide-copy'"
                  @click="
                    copyText(
                      `resp:${operation.id}`,
                      result[operation.id]!.json !== undefined
                        ? JSON.stringify(result[operation.id]!.json, null, 2)
                        : result[operation.id]!.text,
                    )
                  "
                >
                  {{ copiedState === `resp:${operation.id}` ? 'Antwort kopiert' : 'Antwort kopieren' }}
                </UButton>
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
      <div v-if="filtered.length > visibleLimit" class="flex justify-center pt-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="visibleLimit += PAGE_SIZE"
        >
          Weitere anzeigen ({{ filtered.length - visibleLimit }} verbleibend)
        </UButton>
      </div>
    </div>
  </section>
</template>
