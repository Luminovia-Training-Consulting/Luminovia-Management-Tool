<script setup lang="ts">
import { useRuntimeConfig } from '#imports'
import { computed, defineAsyncComponent, reactive, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseLtiLaunchList from '~/components/organisms/CourseLtiLaunchList.vue'
const CourseLtiToolSettings = defineAsyncComponent(
  () => import('~/components/organisms/CourseLtiToolSettings.vue'),
)
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { courseFailure } from '~/lib/course-library'
import { safeRandomUuid } from '~/lib/random-uuid'
import {
  beginLtiDynamicRegistration,
  beginLtiLaunch,
  configureCourseLtiAdvantage,
  configureCourseLtiAgs,
  configureCourseLtiDeepLink,
  loadCourseLtiAgsGrades,
  loadCourseLtiTools,
  loadCourseXapiDeliveryMonitor,
  loadCourseXapiStatements,
  parseLtiDynamicRegistration,
  reviewLtiSelection,
  saveCourseLtiTool,
  type LtiAgsGradeLineItem,
  type LtiDynamicRegistrationDraft,
  type LtiTool,
  type LtiToolDraft,
  type LtiToolList,
  type XapiDeliveryMonitor,
  type XapiStatementsResult,
} from '~/lib/lti'

const agsPageLimit = 10

const props = defineProps<{
  run: string
  readOnly?: boolean
  apiBase?: string
}>()

const failedMessage =
  'Der Vorgang konnte nicht abgeschlossen werden. Prüfe Berechtigung und Konfiguration. Starte den Kurslink bei Bedarf erneut.'

const runtimeConfig = useRuntimeConfig()
const client = usePortal()
const { session } = usePortalAuth()
const toolList = shallowRef<LtiToolList | null>(null)
const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
const retry = ref(0)
const manageOpen = ref(false)
const openTools = reactive<Record<string, boolean>>({})
const editing = shallowRef<LtiTool | null | undefined>(undefined)
const editingId = ref('')
const saving = ref(false)
const busy = ref(false)
const formError = ref('')
const actionError = ref('')
const actionNotice = ref('')
const confirmingWithdraw = shallowRef<{ id: string; title: string }>()
const gradesByTool = reactive<Record<string, LtiAgsGradeLineItem[] | undefined>>({})
const gradesHasMore = reactive<Record<string, boolean | undefined>>({})
const gradesLoading = reactive<Record<string, boolean | undefined>>({})
const xapiMonitor = shallowRef<XapiDeliveryMonitor | null | undefined>(undefined)
const xapiMonitorLoading = ref(false)
const xapiStatements = shallowRef<XapiStatementsResult | undefined>(undefined)
const xapiStatementsLoading = ref(false)
const dynamicPending = ref(false)
const dynamicRedirect = ref('')
const dynamicError = ref('')
let activeController: AbortController | undefined

const isManager = computed(() => Boolean(toolList.value?.can_manage))
const canManage = computed(() => isManager.value && !props.readOnly)
const hasStaffActions = computed(() =>
  Boolean(
    toolList.value?.tools.some(
      (tool) =>
        (!props.readOnly && (tool.can_select || tool.can_withdraw)) ||
        tool.view_grades ||
        Boolean(tool.deep_link_uri),
    ),
  ),
)
const showSettings = computed(() => isManager.value || hasStaffActions.value)
const launchable = computed(() =>
  toolList.value?.can_launch ? toolList.value.tools.filter((tool) => tool.active) : [],
)

function canWithdrawLink(linkId: string): boolean {
  if (props.readOnly) return false
  return Boolean(
    toolList.value?.tools.some((tool) => tool.can_withdraw && tool.links.some((link) => link.id === linkId)),
  )
}

const platformConfig = computed(() => {
  const origin = typeof window !== 'undefined' ? window.location.origin : ''
  const configuredApi = (props.apiBase ?? String(runtimeConfig.public.supabaseUrl ?? ''))
    .trim()
    .replace(/\/+$/, '')
  const apiBase = configuredApi || (origin ? `${origin}/backend` : '')
  return {
    issuer: apiBase,
    oidcUrl: origin ? `${origin}/lti/authorize` : '/lti/authorize',
    jwksUrl: apiBase ? `${apiBase}/functions/v1/learning-lti/jwks` : '',
  }
})

function resetTransient() {
  editing.value = undefined
  editingId.value = ''
  formError.value = ''
  actionError.value = ''
  actionNotice.value = ''
  confirmingWithdraw.value = undefined
  saving.value = false
  busy.value = false
  manageOpen.value = false
  xapiMonitor.value = undefined
  xapiStatements.value = undefined
  dynamicPending.value = false
  dynamicRedirect.value = ''
  dynamicError.value = ''
  for (const key of Object.keys(openTools)) {
    openTools[key] = false
  }
  for (const key of Object.keys(gradesByTool)) {
    gradesByTool[key] = undefined
  }
  for (const key of Object.keys(gradesHasMore)) {
    gradesHasMore[key] = undefined
  }
}

watch(
  [() => props.run, () => session.value?.user.id, retry],
  (next, old, cleanup) => {
    const controller = new AbortController()
    activeController = controller
    cleanup(() => controller.abort())
    const scopeChanged = !old || old[0] !== next[0] || old[1] !== next[1]
    const keepCurrent = !scopeChanged && toolList.value !== null
    if (scopeChanged) {
      resetTransient()
      toolList.value = null
      state.value = 'loading'
    }
    if (!client || !session.value) {
      toolList.value = null
      state.value = 'denied'
      return
    }
    void loadCourseLtiTools(client, props.run, controller.signal)
      .then((data) => {
        if (controller.signal.aborted) return
        toolList.value = data
        state.value = 'ready'
      })
      .catch((error) => {
        if (controller.signal.aborted) return
        const failure = courseFailure(error)
        if (failure === 'denied' || !keepCurrent) {
          toolList.value = null
          state.value = failure
        } else {
          actionError.value = 'Aktualisierung fehlgeschlagen. Bestehende Werkzeuge bleiben sichtbar.'
        }
      })
  },
  { immediate: true, flush: 'sync' },
)

function openNewTool() {
  editing.value = null
  editingId.value = safeRandomUuid()
  formError.value = ''
}
function openEditTool(tool: LtiTool) {
  editing.value = tool
  editingId.value = tool.id
  formError.value = ''
}
function closeForm() {
  editing.value = undefined
  editingId.value = ''
  formError.value = ''
}

async function saveTool(draft: LtiToolDraft) {
  if (!client || !session.value || saving.value || !canManage.value || editing.value === undefined) return
  const signal = activeController?.signal
  const isEdit = editing.value !== null
  saving.value = true
  formError.value = ''
  actionNotice.value = ''
  try {
    await saveCourseLtiTool(client, {
      id: editingId.value,
      run_id: props.run,
      expected_version: editing.value?.version ?? 0,
      ...draft,
    })
    if (signal?.aborted) return
    closeForm()
    actionNotice.value = isEdit ? 'Lernwerkzeug aktualisiert.' : 'Lernwerkzeug registriert.'
    retry.value++
  } catch {
    if (!signal?.aborted) formError.value = failedMessage
  } finally {
    if (!signal?.aborted) saving.value = false
  }
}

async function launchTool(registration: string, resource?: string, mode?: 'select') {
  if (!client || !session.value || busy.value) return
  const signal = activeController?.signal
  busy.value = true
  actionError.value = ''
  try {
    await beginLtiLaunch(client, { registration, resource, mode })
  } catch {
    if (!signal?.aborted) actionError.value = failedMessage
  } finally {
    if (!signal?.aborted) busy.value = false
  }
}

function requestWithdrawLink(link: { id: string; title: string }) {
  if (!canWithdrawLink(link.id) || busy.value) return
  confirmingWithdraw.value = link
}

async function confirmWithdrawLink() {
  const target = confirmingWithdraw.value
  if (!target || !client || !session.value || busy.value || !canWithdrawLink(target.id)) return
  confirmingWithdraw.value = undefined
  const signal = activeController?.signal
  busy.value = true
  actionError.value = ''
  actionNotice.value = ''
  try {
    await reviewLtiSelection(client, target.id, 'withdraw')
    if (signal?.aborted) return
    actionNotice.value = `Verknüpfung „${target.title}“ ausgeblendet.`
    retry.value++
  } catch {
    if (!signal?.aborted) actionError.value = failedMessage
  } finally {
    if (!signal?.aborted) busy.value = false
  }
}

async function saveAdvantage(payload: { tool: LtiTool; publicKey: JsonWebKey | null; nrps: boolean }) {
  if (!client || !session.value || busy.value || !canManage.value) return
  const signal = activeController?.signal
  busy.value = true
  actionError.value = ''
  actionNotice.value = ''
  try {
    await configureCourseLtiAdvantage(client, {
      registrationId: payload.tool.id,
      expectedVersion: payload.tool.version,
      publicKey: payload.publicKey,
      nrps: payload.nrps,
    })
    if (signal?.aborted) return
    actionNotice.value = `LTI Advantage für „${payload.tool.title}“ gespeichert.`
    retry.value++
  } catch {
    if (!signal?.aborted) actionError.value = failedMessage
  } finally {
    if (!signal?.aborted) busy.value = false
  }
}

async function saveAgs(payload: { tool: LtiTool; ags: boolean }) {
  if (!client || !session.value || busy.value || !canManage.value) return
  const signal = activeController?.signal
  busy.value = true
  actionError.value = ''
  actionNotice.value = ''
  try {
    await configureCourseLtiAgs(client, {
      registrationId: payload.tool.id,
      expectedVersion: payload.tool.version,
      ags: payload.ags,
    })
    if (signal?.aborted) return
    actionNotice.value = payload.ags
      ? `Notensynchronisation (AGS) für „${payload.tool.title}“ aktiviert.`
      : `Notensynchronisation (AGS) für „${payload.tool.title}“ deaktiviert.`
    retry.value++
  } catch {
    if (!signal?.aborted) actionError.value = failedMessage
  } finally {
    if (!signal?.aborted) busy.value = false
  }
}

async function saveDeepLink(payload: { tool: LtiTool; selectorUri: string | null }) {
  if (!client || !session.value || busy.value || !canManage.value) return
  const signal = activeController?.signal
  busy.value = true
  actionError.value = ''
  actionNotice.value = ''
  try {
    await configureCourseLtiDeepLink(client, {
      registrationId: payload.tool.id,
      expectedVersion: payload.tool.version,
      selectorUri: payload.selectorUri,
    })
    if (signal?.aborted) return
    actionNotice.value = `Deep-Linking-URL für „${payload.tool.title}“ gespeichert.`
    retry.value++
  } catch {
    if (!signal?.aborted) actionError.value = failedMessage
  } finally {
    if (!signal?.aborted) busy.value = false
  }
}

function resetDynamic() {
  dynamicRedirect.value = ''
  dynamicError.value = ''
}

async function registerDynamic(draft: LtiDynamicRegistrationDraft) {
  if (!client || !session.value || dynamicPending.value || !canManage.value) return
  const signal = activeController?.signal
  dynamicPending.value = true
  dynamicRedirect.value = ''
  dynamicError.value = ''
  try {
    const validated = parseLtiDynamicRegistration(draft)
    const redirect = await beginLtiDynamicRegistration(client, {
      course: props.run,
      ...validated,
    })
    if (!signal?.aborted) dynamicRedirect.value = redirect
  } catch (err) {
    if (!signal?.aborted) {
      const code = err instanceof Error ? err.message : ''
      dynamicError.value =
        code === 'lti_registration_origin'
          ? 'Registrierungs-URL und JWKS-URL müssen HTTPS verwenden und dieselbe Origin besitzen.'
          : code === 'lti_registration_key'
            ? 'Bitte einen gültigen öffentlichen RSA-JWK (JSON mit kty, kid, n, e) angeben.'
            : code === 'lti_registration_url'
              ? 'Bitte gültige HTTPS-URLs (max. 1.500 Zeichen) angeben.'
              : failedMessage
    }
  } finally {
    if (!signal?.aborted) dynamicPending.value = false
  }
}

async function loadGrades(payload: { toolId: string; after?: string | null }) {
  if (!client || !session.value) return
  const signal = activeController?.signal
  gradesLoading[payload.toolId] = true
  actionError.value = ''
  try {
    const page = await loadCourseLtiAgsGrades(
      client,
      { registrationId: payload.toolId, after: payload.after ?? null, limit: agsPageLimit + 1 },
      signal,
    )
    if (signal?.aborted) return
    gradesHasMore[payload.toolId] = page.length > agsPageLimit
    const trimmed = page.slice(0, agsPageLimit)
    gradesByTool[payload.toolId] = payload.after
      ? [...(gradesByTool[payload.toolId] ?? []), ...trimmed]
      : trimmed
  } catch {
    if (!signal?.aborted) actionError.value = 'AGS-Bewertungen konnten nicht geladen werden.'
  } finally {
    if (!signal?.aborted) gradesLoading[payload.toolId] = false
  }
}

async function loadXapiMonitor() {
  if (!client || !session.value || !isManager.value) return
  const signal = activeController?.signal
  xapiMonitorLoading.value = true
  actionError.value = ''
  try {
    const snapshot = await loadCourseXapiDeliveryMonitor(client, props.run, signal)
    if (!signal?.aborted) xapiMonitor.value = snapshot
  } catch {
    if (!signal?.aborted) actionError.value = 'xAPI-Zustellstatus konnte nicht geladen werden.'
  } finally {
    if (!signal?.aborted) xapiMonitorLoading.value = false
  }
}

async function loadXapiStatements(payload: { from: string; until: string }) {
  if (!client || !session.value || !isManager.value) return
  const signal = activeController?.signal
  xapiStatementsLoading.value = true
  actionError.value = ''
  try {
    const data = await loadCourseXapiStatements(
      client,
      { runId: props.run, from: payload.from, until: payload.until },
      signal,
    )
    if (!signal?.aborted) xapiStatements.value = data
  } catch {
    if (!signal?.aborted)
      actionError.value =
        'xAPI-Statements konnten nicht geladen werden (prüfe Zeitraum, max. 366 Tage / 2.000 Einträge).'
  } finally {
    if (!signal?.aborted) xapiStatementsLoading.value = false
  }
}
</script>

<template>
  <section class="min-w-0 space-y-4" aria-label="Externe Lernwerkzeuge">
    <h2 class="text-lg font-semibold tracking-tight">Externe Lernwerkzeuge</h2>
    <UAlert v-if="actionNotice" color="success" variant="subtle" role="status" :description="actionNotice" />
    <AsyncState v-if="state === 'loading'" state="loading" variant="rows" />
    <AsyncState v-else-if="state === 'denied'" state="denied" />
    <AsyncState
      v-else-if="state === 'unavailable'"
      state="unavailable"
      message="Die Lernwerkzeuge konnten nicht geladen werden."
      @retry="retry++"
    />
    <template v-else-if="toolList">
      <CourseLtiLaunchList :tools="launchable" :busy="busy" @launch="launchTool" />
      <CourseLtiToolSettings
        v-if="showSettings"
        :key="run"
        v-model:manage-open="manageOpen"
        :can-manage="canManage"
        :is-manager="isManager"
        :read-only="Boolean(readOnly)"
        :tools="toolList.tools"
        :open-tools="openTools"
        :editing="editing"
        :editing-id="editingId"
        :saving="saving"
        :busy="busy"
        :form-error="formError"
        :platform-config="platformConfig"
        :grades-by-tool="gradesByTool"
        :grades-has-more="gradesHasMore"
        :grades-loading="gradesLoading"
        :xapi-monitor="xapiMonitor"
        :xapi-monitor-loading="xapiMonitorLoading"
        :xapi-statements="xapiStatements"
        :xapi-statements-loading="xapiStatementsLoading"
        :dynamic-pending="dynamicPending"
        :dynamic-redirect="dynamicRedirect"
        :dynamic-error="dynamicError"
        @open-new="openNewTool"
        @open-edit="openEditTool"
        @toggle-tool="(id, open) => (openTools[id] = open)"
        @save="saveTool"
        @cancel="closeForm"
        @select="(toolId) => launchTool(toolId, undefined, 'select')"
        @withdraw="requestWithdrawLink"
        @save-advantage="saveAdvantage"
        @save-ags="saveAgs"
        @save-deep-link="saveDeepLink"
        @load-grades="loadGrades"
        @load-xapi-monitor="loadXapiMonitor"
        @load-xapi-statements="loadXapiStatements"
        @register-dynamic="registerDynamic"
        @reset-dynamic="resetDynamic"
        @refresh="retry++"
      />
      <UAlert
        v-if="readOnly && toolList.can_manage"
        color="info"
        variant="subtle"
        description="Für archivierte Kurse können Werkzeuge nicht geändert werden."
      />
    </template>
    <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :description="actionError" />

    <UModal
      :open="!!confirmingWithdraw"
      title="Verknüpfung ausblenden"
      :description="confirmingWithdraw?.title ?? 'Deep-Link-Verknüpfung ausblenden.'"
      :dismissible="!busy"
      @update:open="!$event && !busy && (confirmingWithdraw = undefined)"
    >
      <template #body>
        <p class="text-sm text-muted">
          Die ausgewählte Deep-Link-Verknüpfung wird für diesen Kurs ausgeblendet.
        </p>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="confirmingWithdraw = undefined"
          >
            Abbrechen
          </UButton>
          <UButton
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="confirmWithdrawLink"
          >
            Ausblenden bestätigen
          </UButton>
        </div>
      </template>
    </UModal>
  </section>
</template>
