<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue'
import { useRuntimeConfig } from '#imports'
import { RouterLink } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import StatusNotice from '~/components/atoms/StatusNotice.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ApiCatalogueBrowser from '~/components/organisms/ApiCatalogueBrowser.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  OpenApiLoadError,
  allowedExplorerRequest,
  executeExplorerRequest,
  listApiOperations,
  loadOpenApiDocument,
  type ApiOperation,
  type ExplorerExecutionResult,
  type OpenApiDocument,
} from '~/lib/developer-api'

const props = defineProps<{
  mode: 'hub' | 'docs' | 'swagger'
}>()

const runtimeConfig = useRuntimeConfig()
const { session } = usePortalAuth()

const doc = shallowRef<OpenApiDocument>()
const loadedSource = ref('')
const loading = ref(false)
const unavailable = ref(false)
const authorized = ref(false)
const busy = reactive<Record<string, boolean>>({})
const result = reactive<Record<string, ExplorerExecutionResult | undefined>>({})

let loadController: AbortController | undefined
const execControllers = new Map<string, AbortController>()

const operations = computed(() => (doc.value ? listApiOperations(doc.value) : []))
const signedIn = computed(() => Boolean(session.value?.access_token))
const interactive = computed(() => props.mode === 'docs' && signedIn.value && authorized.value)

const headerCopy = computed(() => {
  if (props.mode === 'docs') {
    return {
      title: 'API-Dokumentation',
      description:
        'Durchsuche dokumentierte Operationen und führe freigegebene Anfragen optional mit deinem aktuellen Portal-Konto aus.',
    }
  }
  if (props.mode === 'swagger') {
    return {
      title: 'Swagger UI',
      description:
        'Schreibgeschützte Referenz für Pfade, Parameter, Anfragekörper und Antwortformate.',
    }
  }
  return {
    title: 'API & Integrationen',
    description:
      'Schnittstellen nachschlagen, dokumentierte Anfragen testen und OpenAPI-Spezifikationen herunterladen.',
  }
})

function clearExecutions() {
  for (const controller of execControllers.values()) controller.abort()
  execControllers.clear()
  for (const key of Object.keys(busy)) delete busy[key]
  for (const key of Object.keys(result)) delete result[key]
}

async function loadDocument() {
  loadController?.abort()
  clearExecutions()
  const controller = new AbortController()
  loadController = controller
  loading.value = true
  unavailable.value = false
  doc.value = undefined
  loadedSource.value = ''

  try {
    if (props.mode === 'docs') {
      try {
        doc.value = await loadOpenApiDocument('/api/explorer.json', controller.signal)
        loadedSource.value = '/api/explorer.json'
      } catch (error) {
        if (controller.signal.aborted) return
        if (error instanceof OpenApiLoadError && error.status === 404) {
          doc.value = await loadOpenApiDocument('/api/openapi.json', controller.signal)
          loadedSource.value = '/api/openapi.json'
        } else {
          throw error
        }
      }
    } else {
      doc.value = await loadOpenApiDocument('/api/openapi.json', controller.signal)
      loadedSource.value = '/api/openapi.json'
    }
  } catch {
    if (!controller.signal.aborted) unavailable.value = true
  } finally {
    if (!controller.signal.aborted) loading.value = false
  }
}

function toggleAuthorization() {
  if (!signedIn.value) {
    authorized.value = false
    return
  }
  authorized.value = !authorized.value
  if (!authorized.value) clearExecutions()
}

function resolveTargetConfig(): { backendUrl: string; allowedOrigins: string[]; apikey?: string } | null {
  if (typeof window === 'undefined') return null
  const browserOrigin = window.location.origin
  const configured = String(runtimeConfig.public.supabaseUrl ?? '').trim()
  if (!configured) {
    return { backendUrl: browserOrigin, allowedOrigins: [browserOrigin] }
  }
  try {
    const resolved = new URL(configured, browserOrigin)
    const publishable = String(runtimeConfig.public.supabasePublishableKey ?? '').trim()
    return {
      backendUrl: resolved.href.replace(/\/+$/, ''),
      allowedOrigins: [browserOrigin, resolved.origin],
      ...(publishable ? { apikey: publishable } : {}),
    }
  } catch {
    return null
  }
}

async function onExecute(payload: {
  operation: ApiOperation
  query: Record<string, string>
  body: string
}) {
  if (props.mode !== 'docs') return
  const id = payload.operation.id
  const token = session.value?.access_token
  if (!token || !authorized.value) {
    result[id] = {
      ok: false,
      status: 0,
      statusText: '',
      headers: {},
      text: '',
      error: 'Bitte melde dich an und aktiviere API-Anfragen für dein Konto.',
    }
    return
  }
  if (!doc.value || !allowedExplorerRequest(payload.operation.path, payload.operation.method, doc.value)) {
    result[id] = {
      ok: false,
      status: 0,
      statusText: '',
      headers: {},
      text: '',
      error: 'Diese Operation ist im geladenen Dokument nicht freigegeben.',
    }
    return
  }
  const target = resolveTargetConfig()
  if (!target) {
    result[id] = {
      ok: false,
      status: 0,
      statusText: '',
      headers: {},
      text: '',
      error: 'Backend-Zieladresse ist nicht gültig konfiguriert.',
    }
    return
  }

  execControllers.get(id)?.abort()
  const controller = new AbortController()
  execControllers.set(id, controller)
  busy[id] = true
  result[id] = undefined
  try {
    const response = await executeExplorerRequest({
      backendUrl: target.backendUrl,
      allowedOrigins: target.allowedOrigins,
      accessToken: token,
      apikey: target.apikey,
      doc: doc.value,
      path: payload.operation.path,
      method: payload.operation.method,
      queryParams: payload.query,
      jsonBody: payload.body,
      signal: controller.signal,
    })
    if (!controller.signal.aborted) {
      result[id] = response
    }
  } finally {
    if (execControllers.get(id) === controller) {
      execControllers.delete(id)
      busy[id] = false
    }
  }
}

watch(
  () => props.mode,
  () => {
    authorized.value = false
    void loadDocument()
  },
  { immediate: true },
)

watch(
  () => session.value?.user.id,
  () => {
    authorized.value = false
    clearExecutions()
  },
)

onBeforeUnmount(() => {
  loadController?.abort()
  clearExecutions()
})
</script>
<template>
  <section class="grid min-w-0 gap-5">
    <PageHeader :level="1" :title="headerCopy.title" :description="headerCopy.description">
      <template #actions>
        <Button v-if="mode !== 'hub'" variant="outline" as-child>
          <RouterLink to="/api">API &amp; Integrationen</RouterLink>
        </Button>
        <Button v-if="mode !== 'docs'" :variant="mode === 'hub' ? 'default' : 'outline'" as-child>
          <RouterLink to="/api/docs">API-Dokumentation</RouterLink>
        </Button>
        <Button v-if="mode !== 'swagger'" variant="outline" as-child>
          <RouterLink to="/api/swagger">Swagger UI</RouterLink>
        </Button>
        <Button variant="outline" as-child>
          <a href="/api/openapi.json" download>OpenAPI JSON</a>
        </Button>
      </template>
    </PageHeader>

    <div v-if="mode === 'hub'" class="grid gap-4 md:grid-cols-3">
      <Card class="grid content-between gap-3">
        <div class="space-y-1">
          <h2 class="text-base font-semibold">API-Dokumentation</h2>
          <p class="text-sm text-muted-foreground">
            Interaktive Übersicht zum Durchsuchen und Testen freigegebener Operationen mit deinem Konto.
          </p>
        </div>
        <Button as-child>
          <RouterLink to="/api/docs">Dokumentation öffnen</RouterLink>
        </Button>
      </Card>
      <Card class="grid content-between gap-3">
        <div class="space-y-1">
          <h2 class="text-base font-semibold">Swagger UI</h2>
          <p class="text-sm text-muted-foreground">
            Schreibgeschützte Referenz für Parameter, Anfragekörper und Antwortformate.
          </p>
        </div>
        <Button variant="outline" as-child>
          <RouterLink to="/api/swagger">Referenz öffnen</RouterLink>
        </Button>
      </Card>
      <Card class="grid content-between gap-3">
        <div class="space-y-1">
          <h2 class="text-base font-semibold">OpenAPI JSON</h2>
          <p class="text-sm text-muted-foreground">
            Lade die vollständige OpenAPI-3.x-Spezifikation für deine Werkzeuge herunter.
          </p>
        </div>
        <Button variant="outline" as-child>
          <a href="/api/openapi.json" download>Spezifikation laden</a>
        </Button>
      </Card>
    </div>

    <div v-if="mode === 'docs'" class="flex flex-wrap items-center justify-between gap-3">
      <StatusNotice :tone="interactive ? 'warning' : 'info'" class="min-w-0 flex-1">
        <template v-if="!signedIn">
          Bitte melde dich an, um API-Anfragen auszuführen. Der Katalog bleibt schreibgeschützt lesbar.
        </template>
        <template v-else-if="interactive">
          Anfragen verwenden deine aktuellen Rechte und können echte Daten ändern.
        </template>
        <template v-else>
          Anfragen sind deaktiviert. Du kannst den Katalog durchsuchen und Anfragen bei Bedarf aktivieren.
        </template>
      </StatusNotice>
      <Button
        :variant="authorized ? 'secondary' : 'default'"
        :aria-pressed="authorized"
        :disabled="!signedIn"
        @click="toggleAuthorization"
      >
        {{ authorized ? 'Anfragen deaktivieren' : 'Mit meinem Konto autorisieren' }}
      </Button>
    </div>

    <StatusNotice v-else tone="info">
      Nur Leseansicht: In dieser Ansicht werden keine API-Anfragen an das Backend ausgeführt.
    </StatusNotice>

    <Card class="grid min-w-0 gap-4">
      <div v-if="doc?.info" class="flex flex-wrap items-baseline justify-between gap-2">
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

      <AsyncState v-if="loading" state="loading" />
      <AsyncState
        v-else-if="unavailable"
        state="unavailable"
        message="Die OpenAPI-Spezifikation konnte nicht geladen werden."
        @retry="loadDocument"
      />
      <AsyncState
        v-else-if="!operations.length"
        state="empty"
        message="Keine dokumentierten API-Operationen verfügbar."
      />
      <ApiCatalogueBrowser
        v-else
        :operations="operations"
        :interactive="interactive"
        :busy="busy"
        :result="result"
        @execute="onExecute"
      />
    </Card>
  </section>
</template>
