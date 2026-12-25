<script setup lang="ts">
import { useRuntimeConfig } from '#imports'
import { computed, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import ApiAuthBanner from '~/components/molecules/ApiAuthBanner.vue'
import ApiPageActions from '~/components/molecules/ApiPageActions.vue'
import ApiSpecHeader from '~/components/molecules/ApiSpecHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ApiCatalogueBrowser from '~/components/organisms/ApiCatalogueBrowser.vue'
import ApiHubCards from '~/components/organisms/ApiHubCards.vue'
import { useAcademyAuthority } from '~/composables/useAcademyAuthority'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { hasAdminAccess } from '~/lib/navigation'
import { portalCardClass } from '~/lib/tones'
import {
  OpenApiLoadError,
  allowedExplorerRequest,
  executeExplorerRequest,
  listApiOperations,
  loadOpenApiDocument,
  resolveOpenApiBaseUrl,
  type ApiOperation,
  type ExplorerExecutionResult,
  type OpenApiDocument,
} from '~/lib/developer-api'

const props = defineProps<{ mode: 'hub' | 'docs' | 'swagger' }>()
const runtimeConfig = useRuntimeConfig()
const { session, permissions } = usePortalAuth()
const { capabilities, state: installationState, refresh: refreshInstallation } = useInstallation()
const {
  directory: academyDirectory,
  status: academyAuthorityStatus,
  reload: reloadAcademyAuthority,
} = useAcademyAuthority()
const {
  roles,
  loaded: rolesLoaded,
  error: rolesError,
  retry: retryRoles,
} = useSessionRoles(() =>
  Boolean(capabilities.value && !capabilities.value.academy && !hasAdminAccess(permissions.value)),
)

const accessState = computed<'loading' | 'allowed' | 'denied' | 'unavailable'>(() => {
  if (installationState.value === 'loading') return 'loading'
  if (installationState.value === 'unavailable') return 'unavailable'
  if (installationState.value === 'denied' || !capabilities.value) return 'denied'
  if (capabilities.value.academy) {
    if (academyDirectory.value) return 'allowed'
    if (academyAuthorityStatus.value === 'loading') return 'loading'
    if (academyAuthorityStatus.value === 'unavailable') return 'unavailable'
    return 'denied'
  }
  if (hasAdminAccess(permissions.value)) return 'allowed'
  if (rolesError.value) return rolesError.value
  if (!rolesLoaded.value) return 'loading'
  return roles.value.some((role) => role === 'admin' || role === 'owner') ? 'allowed' : 'denied'
})

function retryAccess() {
  if (installationState.value === 'unavailable') refreshInstallation()
  else if (capabilities.value?.academy) reloadAcademyAuthority()
  else retryRoles()
}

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
const catalogueBaseUrl = computed(() => {
  const browserOrigin = typeof window !== 'undefined' ? window.location.origin : undefined
  return resolveOpenApiBaseUrl(doc.value, String(runtimeConfig.public.supabaseUrl ?? ''), browserOrigin)
})
const signedIn = computed(() => Boolean(session.value?.access_token))
const interactive = computed(
  () => accessState.value === 'allowed' && props.mode === 'docs' && signedIn.value && authorized.value,
)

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
      description: 'Schreibgeschützte Referenz für Pfade, Parameter, Anfragekörper und Antwortformate.',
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
  if (accessState.value !== 'allowed') return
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
  if (accessState.value !== 'allowed' || !signedIn.value) {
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
  const allowedOrigins = [browserOrigin]
  let publishable = ''
  if (configured) {
    try {
      const resolved = new URL(configured, browserOrigin)
      if (resolved.origin !== browserOrigin) allowedOrigins.push(resolved.origin)
      publishable = String(runtimeConfig.public.supabasePublishableKey ?? '').trim()
    } catch {
      return null
    }
  }
  const backendUrl = resolveOpenApiBaseUrl(doc.value, configured || browserOrigin, browserOrigin)
  if (!backendUrl) return null
  return {
    backendUrl,
    allowedOrigins,
    ...(publishable ? { apikey: publishable } : {}),
  }
}

async function onExecute(payload: { operation: ApiOperation; query: Record<string, string>; body: string }) {
  if (accessState.value !== 'allowed' || props.mode !== 'docs') return
  const id = payload.operation.id
  const token = session.value?.access_token
  const fail = (error: string) => {
    result[id] = { ok: false, status: 0, statusText: '', headers: {}, text: '', error }
  }
  if (!token || !authorized.value)
    return fail('Bitte melde dich an und aktiviere API-Anfragen für dein Konto.')
  if (!doc.value || !allowedExplorerRequest(payload.operation.path, payload.operation.method, doc.value))
    return fail('Diese Operation ist im geladenen Dokument nicht freigegeben.')
  const target = resolveTargetConfig()
  if (!target) return fail('Backend-Zieladresse ist nicht gültig konfiguriert.')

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
    if (!controller.signal.aborted) result[id] = response
  } finally {
    if (execControllers.get(id) === controller) {
      execControllers.delete(id)
      busy[id] = false
    }
  }
}

watch(
  [() => props.mode, accessState],
  ([, access]) => {
    authorized.value = false
    if (access === 'allowed') {
      void loadDocument()
      return
    }
    loadController?.abort()
    clearExecutions()
    doc.value = undefined
    loadedSource.value = ''
    unavailable.value = false
    loading.value = false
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
  <AsyncState v-if="accessState !== 'allowed'" :state="accessState" @retry="retryAccess" />
  <section v-else class="grid min-w-0 gap-5">
    <PageHeader :level="2" accent="lilac" :title="headerCopy.title" :description="headerCopy.description">
      <template #actions>
        <ApiPageActions :mode="mode" />
      </template>
    </PageHeader>
    <ApiHubCards v-if="mode === 'hub'" />
    <ApiAuthBanner
      :mode="mode"
      :signed-in="signedIn"
      :authorized="authorized"
      :interactive="interactive"
      @toggle-auth="toggleAuthorization"
    />
    <UCard
      :class="[portalCardClass({ accent: 'lilac' }), 'min-w-0 rounded-2xl']"
      :ui="{ body: 'grid min-w-0 gap-4' }"
    >
      <ApiSpecHeader v-if="doc" :doc="doc" :loaded-source="loadedSource" />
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
        :base-url="catalogueBaseUrl"
        :servers="doc?.servers"
        :interactive="interactive"
        :busy="busy"
        :result="result"
        @execute="onExecute"
      />
    </UCard>
  </section>
</template>
