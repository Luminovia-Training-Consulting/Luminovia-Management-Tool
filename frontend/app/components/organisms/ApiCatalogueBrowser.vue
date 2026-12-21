<script setup lang="ts">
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
import { parseQueryString, type ApiOperation, type ExplorerExecutionResult } from '~/lib/developer-api'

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
const queryFields = reactive<Record<string, Record<string, string>>>({})
const extraQueryDrafts = reactive<Record<string, string>>({})
const bodyDrafts = reactive<Record<string, string>>({})

const tags = computed(() =>
  [...new Set(props.operations.map((op) => op.tag))].sort((a, b) => a.localeCompare(b, 'de')),
)

const filtered = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return props.operations.filter((op) => {
    if (selectedTag.value && op.tag !== selectedTag.value) return false
    if (!term) return true
    return [op.path, op.method, op.tag, op.summary, op.description].some((value) =>
      value.toLocaleLowerCase('de').includes(term),
    )
  })
})

function queryParameters(operation: ApiOperation) {
  return operation.parameters.filter((param) => param.in === 'query')
}

function supportsBody(operation: ApiOperation) {
  return operation.method !== 'get' && operation.method !== 'head' && operation.method !== 'options'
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

function submit(operation: ApiOperation) {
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
  emit('execute', {
    operation,
    query,
    body: supportsBody(operation) ? (bodyDrafts[operation.id] ?? '') : '',
  })
}

function resultSummary(entry: ExplorerExecutionResult) {
  if (entry.error) return entry.error
  return entry.statusText ? `HTTP ${entry.status} ${entry.statusText}` : `HTTP ${entry.status}`
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <div class="flex flex-wrap items-end gap-3">
      <SearchField
        v-model="search"
        label="API-Operationen durchsuchen"
        placeholder="Pfad, Methode oder Beschreibung"
        class="min-w-60 flex-1"
      />
      <FieldLabel label="Gruppe" class="min-w-48">
        <Select v-model="selectedTag" aria-label="API-Gruppe filtern">
          <option value="">Alle Gruppen</option>
          <option v-for="tag in tags" :key="tag" :value="tag">{{ tag }}</option>
        </Select>
      </FieldLabel>
    </div>

    <p class="text-xs text-muted-foreground" aria-live="polite">
      {{ filtered.length }} von {{ operations.length }} Operationen
    </p>

    <EmptyHint v-if="!filtered.length" message="Keine passenden API-Operationen gefunden." />

    <div v-else class="grid min-w-0 gap-3">
      <ApiOperationRow v-for="operation in filtered" :key="operation.id" :operation="operation">
        <template v-if="interactive" #try>
          <form class="grid min-w-0 gap-3" @submit.prevent="submit(operation)">
            <h4 class="text-sm font-semibold">Anfrage testen</h4>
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
            <FieldLabel
              v-else
              label="Query-Parameter"
              hint="Optional im Format key=value&weitere=wert"
            >
              <Input
                :model-value="getExtraQuery(operation.id)"
                placeholder="limit=10"
                @update:model-value="setExtraQuery(operation.id, $event)"
              />
            </FieldLabel>

            <FieldLabel
              v-if="supportsBody(operation)"
              label="JSON-Body"
              hint="Optionaler JSON-Anfragekörper"
            >
              <Textarea
                :model-value="getBodyDraft(operation.id)"
                placeholder="{}"
                class="font-mono text-xs"
                @update:model-value="setBodyDraft(operation.id, $event)"
              />
            </FieldLabel>

            <div class="flex flex-wrap items-center gap-2">
              <Button type="submit" :disabled="Boolean(busy[operation.id])">
                {{ busy[operation.id] ? 'Wird ausgeführt…' : 'Anfrage senden' }}
              </Button>
            </div>

            <div v-if="result[operation.id]" class="grid min-w-0 gap-2">
              <StatusNotice
                :tone="result[operation.id]!.ok ? 'success' : 'destructive'"
                :role="result[operation.id]!.ok ? 'status' : 'alert'"
              >
                {{ resultSummary(result[operation.id]!) }}
              </StatusNotice>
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
