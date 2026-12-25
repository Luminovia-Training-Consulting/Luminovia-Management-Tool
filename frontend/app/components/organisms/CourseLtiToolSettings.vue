<script setup lang="ts">
import { computed, defineAsyncComponent, reactive, ref, watch } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import JsonPreview from '~/components/atoms/JsonPreview.vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import SearchField from '~/components/atoms/SearchField.vue'
const LtiToolForm = defineAsyncComponent(() => import('~/components/organisms/LtiToolForm.vue'))
const CourseLtiDynamicRegistration = defineAsyncComponent(
  () => import('~/components/organisms/CourseLtiDynamicRegistration.vue'),
)
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'
import type {
  LtiAgsGradeLineItem,
  LtiDynamicRegistrationDraft,
  LtiTool,
  LtiToolDraft,
  XapiDeliveryMonitor,
  XapiStatementsResult,
} from '~/lib/lti'

function toLocalDatetimeInput(date: Date): string {
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}

const manageOpen = defineModel<boolean>('manageOpen', { required: true })

const props = withDefaults(
  defineProps<{
    tools: LtiTool[]
    openTools: Record<string, boolean>
    canManage?: boolean
    isManager?: boolean
    readOnly?: boolean
    editing?: LtiTool | null
    editingId: string
    saving: boolean
    busy: boolean
    formError: string
    platformConfig?: { issuer: string; oidcUrl: string; jwksUrl: string }
    gradesByTool?: Record<string, LtiAgsGradeLineItem[] | undefined>
    gradesHasMore?: Record<string, boolean | undefined>
    gradesLoading?: Record<string, boolean | undefined>
    xapiMonitor?: XapiDeliveryMonitor | null
    xapiMonitorLoading?: boolean
    xapiStatements?: XapiStatementsResult
    xapiStatementsLoading?: boolean
    dynamicPending?: boolean
    dynamicRedirect?: string
    dynamicError?: string
  }>(),
  { canManage: true, isManager: false, readOnly: false },
)

const managerRead = computed(() => props.canManage || props.isManager)
const visibleTools = computed(() =>
  managerRead.value
    ? props.tools
    : props.tools.filter(
        (tool) =>
          (!props.readOnly && (tool.can_select || tool.can_withdraw)) ||
          tool.view_grades ||
          Boolean(tool.deep_link_uri),
      ),
)

const emit = defineEmits<{
  openNew: []
  openEdit: [tool: LtiTool]
  toggleTool: [id: string, open: boolean]
  save: [draft: LtiToolDraft]
  cancel: []
  select: [toolId: string]
  withdraw: [link: { id: string; title: string }]
  saveAdvantage: [payload: { tool: LtiTool; publicKey: JsonWebKey | null; nrps: boolean }]
  saveAgs: [payload: { tool: LtiTool; ags: boolean }]
  saveDeepLink: [payload: { tool: LtiTool; selectorUri: string | null }]
  loadGrades: [payload: { toolId: string; after?: string | null }]
  loadXapiMonitor: []
  loadXapiStatements: [payload: { from: string; until: string }]
  registerDynamic: [draft: LtiDynamicRegistrationDraft]
  resetDynamic: []
  refresh: []
}>()

const copiedKey = ref('')
const jwkDrafts = reactive<Record<string, string>>({})
const nrpsDrafts = reactive<Record<string, boolean>>({})
const deepLinkDrafts = reactive<Record<string, string>>({})
const localErrors = reactive<Record<string, string>>({})
const syncedVersions = new Map<string, number>()
const xapiFrom = ref(toLocalDatetimeInput(new Date(Date.now() - 7 * 86_400_000)))
const xapiUntil = ref(toLocalDatetimeInput(new Date()))
const xapiError = ref('')
const xapiFilter = ref('')

const xapiPresets = [
  { label: '24 Std.', hours: 24 },
  { label: '7 Tage', hours: 24 * 7 },
  { label: '30 Tage', hours: 24 * 30 },
] as const

function applyXapiPreset(hours: number) {
  const now = new Date()
  xapiUntil.value = toLocalDatetimeInput(now)
  xapiFrom.value = toLocalDatetimeInput(new Date(now.getTime() - hours * 3_600_000))
  xapiError.value = ''
}

function statementText(statement: unknown): {
  id: string
  timestamp: string
  actor: string
  verb: string
  object: string
} {
  if (!statement || typeof statement !== 'object') {
    return { id: '', timestamp: '', actor: '', verb: '', object: '' }
  }
  const s = statement as Record<string, unknown>
  const actorObj = s.actor && typeof s.actor === 'object' ? (s.actor as Record<string, unknown>) : null
  const verbObj = s.verb && typeof s.verb === 'object' ? (s.verb as Record<string, unknown>) : null
  const verbDisplay =
    verbObj?.display && typeof verbObj.display === 'object'
      ? (verbObj.display as Record<string, unknown>)
      : null
  const obj = s.object && typeof s.object === 'object' ? (s.object as Record<string, unknown>) : null
  const def =
    obj?.definition && typeof obj.definition === 'object' ? (obj.definition as Record<string, unknown>) : null
  const defName = def?.name && typeof def.name === 'object' ? (def.name as Record<string, unknown>) : null
  const actor = String(
    actorObj?.name ??
      actorObj?.mbox ??
      (actorObj?.account && typeof actorObj.account === 'object'
        ? (actorObj.account as Record<string, unknown>).name
        : '') ??
      '',
  )
  const verb = String(verbDisplay?.de ?? verbDisplay?.en ?? verbDisplay?.['en-US'] ?? verbObj?.id ?? '')
  const objectLabel = String(defName?.de ?? defName?.en ?? defName?.['en-US'] ?? obj?.id ?? '')
  return {
    id: typeof s.id === 'string' ? s.id : '',
    timestamp: typeof s.timestamp === 'string' ? s.timestamp : '',
    actor,
    verb,
    object: objectLabel,
  }
}

const filteredXapiStatements = computed(() => {
  const list = props.xapiStatements?.statements ?? []
  const term = xapiFilter.value.trim().toLocaleLowerCase('de')
  if (!term) return list
  return list.filter((item) => {
    const meta = statementText(item)
    return [meta.actor, meta.verb, meta.object, meta.id].some((field) =>
      field.toLocaleLowerCase('de').includes(term),
    )
  })
})

const filteredXapiPreview = computed<XapiStatementsResult | undefined>(() => {
  if (!props.xapiStatements) return undefined
  return {
    ...props.xapiStatements,
    statements: filteredXapiStatements.value,
  }
})

function exportXapiJson() {
  if (!filteredXapiPreview.value) return
  saveBlob(
    new Blob([JSON.stringify(filteredXapiPreview.value, null, 2)], {
      type: 'application/json;charset=utf-8',
    }),
    'luminovia-xapi-statements.json',
  )
}

function exportXapiCsv() {
  if (!filteredXapiStatements.value.length) return
  downloadCsv(
    'luminovia-xapi-statements.csv',
    ['ID', 'Zeitstempel', 'Akteur', 'Verb', 'Objekt'],
    filteredXapiStatements.value.map((item) => {
      const meta = statementText(item)
      return [meta.id, meta.timestamp, meta.actor, meta.verb, meta.object]
    }),
  )
}

function exportAgsCsv(tool: LtiTool) {
  const items = props.gradesByTool?.[tool.id] ?? []
  if (!items.length) return
  const rows: (string | number | null)[][] = []
  for (const item of items) {
    if (!item.results.length) {
      rows.push([item.label, item.maximum, item.graded, '', '', '', ''])
      continue
    }
    for (const res of item.results) {
      rows.push([
        item.label,
        item.maximum,
        item.graded,
        res.name,
        res.score,
        res.grading_progress,
        res.comment,
      ])
    }
  }
  downloadCsv(
    `luminovia-ags-${tool.id.slice(0, 8)}.csv`,
    ['Eintrag', 'Maximalpunkte', 'Bewertet', 'Teilnehmende:r', 'Punkte', 'Fortschritt', 'Kommentar'],
    rows,
  )
}

watch(
  () => props.tools,
  (list) => {
    const activeIds = new Set(list.map((tool) => tool.id))
    for (const id of [...syncedVersions.keys()]) {
      if (!activeIds.has(id)) {
        syncedVersions.delete(id)
        delete jwkDrafts[id]
        delete nrpsDrafts[id]
        delete deepLinkDrafts[id]
        delete localErrors[id]
      }
    }
    for (const tool of list) {
      if (syncedVersions.get(tool.id) !== tool.version) {
        jwkDrafts[tool.id] = tool.tool_public_key ? JSON.stringify(tool.tool_public_key, null, 2) : ''
        nrpsDrafts[tool.id] = Boolean(tool.nrps_enabled)
        deepLinkDrafts[tool.id] = tool.deep_link_uri ?? ''
        localErrors[tool.id] = ''
        syncedVersions.set(tool.id, tool.version)
      }
    }
  },
  { immediate: true },
)

async function copyText(key: string, value: string | undefined) {
  if (!value) return
  try {
    await navigator.clipboard.writeText(value)
    copiedKey.value = key
    setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 2000)
  } catch {
    copiedKey.value = ''
  }
}

function isValidRsaPublicJwk(candidate: unknown): candidate is JsonWebKey {
  if (!candidate || typeof candidate !== 'object' || Array.isArray(candidate)) return false
  const record = candidate as Record<string, unknown>
  if (record.kty !== 'RSA') return false
  if (typeof record.kid !== 'string' || !record.kid.trim()) return false
  if (typeof record.n !== 'string' || !record.n.trim()) return false
  if (typeof record.e !== 'string' || !record.e.trim()) return false
  if ('alg' in record && record.alg === null) return false
  if ('use' in record && record.use === null) return false
  if ('d' in record && record.d !== undefined) return false
  return true
}

function submitAdvantage(tool: LtiTool) {
  localErrors[tool.id] = ''
  const raw = (jwkDrafts[tool.id] ?? '').trim()
  let parsedKey: JsonWebKey | null = null
  if (raw) {
    if (raw.length > 4096) {
      localErrors[tool.id] = 'Öffentlicher RSA-JWK ist zu lang (max. 4.096 Zeichen).'
      return
    }
    try {
      const candidate: unknown = JSON.parse(raw)
      if (!isValidRsaPublicJwk(candidate)) {
        throw new Error('invalid')
      }
      parsedKey = candidate
    } catch {
      localErrors[tool.id] =
        'Bitte einen gültigen öffentlichen RSA-JWK (JSON mit kty: "RSA", kid, n, e und ohne privaten Schlüssel d) angeben.'
      return
    }
  }
  emit('saveAdvantage', {
    tool,
    publicKey: parsedKey,
    nrps: Boolean(nrpsDrafts[tool.id]),
  })
}

function submitDeepLink(tool: LtiTool) {
  localErrors[tool.id] = ''
  const raw = (deepLinkDrafts[tool.id] ?? '').trim()
  if (raw) {
    try {
      const url = new URL(raw)
      if (url.protocol !== 'https:') throw new Error('https')
    } catch {
      localErrors[tool.id] = 'Deep-Linking-URL muss eine gültige HTTPS-Adresse sein.'
      return
    }
  }
  emit('saveDeepLink', { tool, selectorUri: raw || null })
}

function submitXapiWindow() {
  xapiError.value = ''
  const fromDate = new Date(xapiFrom.value)
  const untilDate = new Date(xapiUntil.value)
  if (
    Number.isNaN(fromDate.getTime()) ||
    Number.isNaN(untilDate.getTime()) ||
    untilDate.getTime() <= fromDate.getTime()
  ) {
    xapiError.value = 'Bitte einen gültigen Zeitraum angeben (Ende nach Beginn).'
    return
  }
  emit('loadXapiStatements', { from: fromDate.toISOString(), until: untilDate.toISOString() })
}
</script>

<template>
  <PortalDisclosure
    v-model:open="manageOpen"
    :label="
      canManage
        ? 'Lernwerkzeuge verwalten'
        : managerRead
          ? 'Lernwerkzeuge ansehen (schreibgeschützt)'
          : 'Lernwerkzeug-Funktionen (Auswahl & Bewertungen)'
    "
  >
    <div class="space-y-4">
      <UCard
        v-if="managerRead && platformConfig"
        :class="portalCardClass({ accent: 'blue' })"
        :ui="{ body: 'grid gap-3 p-4 text-sm' }"
      >
        <h3 class="font-display font-semibold">Plattform-Konfiguration (LTI 1.3)</h3>
        <div class="grid gap-2">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <KeyValue
              label="Issuer / API-Basis"
              :value="platformConfig.issuer || '—'"
              mono
              class="min-w-0 flex-1 break-all"
            />
            <UButton
              v-if="platformConfig.issuer"
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              :icon="copiedKey === 'issuer' ? 'i-lucide-check' : 'i-lucide-copy'"
              class="rounded-full"
              @click="copyText('issuer', platformConfig.issuer)"
            >
              {{ copiedKey === 'issuer' ? 'Kopiert' : 'Kopieren' }}
            </UButton>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <KeyValue
              label="OIDC-Autorisierungs-URL"
              :value="platformConfig.oidcUrl"
              mono
              class="min-w-0 flex-1 break-all"
            />
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              :icon="copiedKey === 'oidc' ? 'i-lucide-check' : 'i-lucide-copy'"
              class="rounded-full"
              @click="copyText('oidc', platformConfig.oidcUrl)"
            >
              {{ copiedKey === 'oidc' ? 'Kopiert' : 'Kopieren' }}
            </UButton>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <KeyValue
              label="JWKS-URL"
              :value="platformConfig.jwksUrl || '—'"
              mono
              class="min-w-0 flex-1 break-all"
            />
            <UButton
              v-if="platformConfig.jwksUrl"
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              :icon="copiedKey === 'jwks' ? 'i-lucide-check' : 'i-lucide-copy'"
              class="rounded-full"
              @click="copyText('jwks', platformConfig.jwksUrl)"
            >
              {{ copiedKey === 'jwks' ? 'Kopiert' : 'Kopieren' }}
            </UButton>
          </div>
        </div>
      </UCard>

      <UButton v-if="canManage" type="button" color="neutral" variant="soft" @click="emit('openNew')">
        Lernwerkzeug registrieren
      </UButton>

      <CourseLtiDynamicRegistration
        v-if="canManage"
        :pending="Boolean(dynamicPending)"
        :redirect="dynamicRedirect ?? ''"
        :error="dynamicError ?? ''"
        @register="emit('registerDynamic', $event)"
        @reset="emit('resetDynamic')"
        @refresh="emit('refresh')"
      />

      <UModal
        :open="canManage && editing !== undefined"
        :title="editing ? `Lernwerkzeug bearbeiten: ${editing.title}` : 'Lernwerkzeug registrieren'"
        :description="
          editing
            ? 'Konfiguration und Freigaben des ausgewählten LTI-Lernwerkzeugs anpassen.'
            : 'Neues externes LTI-Lernwerkzeug für diesen Kurs registrieren.'
        "
        :ui="{ content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] max-w-none overflow-y-auto' }"
        @update:open="!$event && !saving && emit('cancel')"
      >
        <template #body>
          <LtiToolForm
            v-if="canManage && editing !== undefined"
            :key="editingId"
            :tool="editing"
            :busy="saving"
            :error="formError"
            @save="emit('save', $event)"
            @cancel="emit('cancel')"
          />
        </template>
      </UModal>

      <div v-if="visibleTools.length" class="space-y-3">
        <PortalDisclosure
          v-for="tool in visibleTools"
          :key="tool.id"
          :open="Boolean(openTools[tool.id])"
          :label="`Einstellungen für ${tool.title}`"
          @update:open="emit('toggleTool', tool.id, $event)"
        >
          <div class="space-y-4">
            <div v-if="managerRead" class="flex flex-wrap gap-2">
              <UBadge
                :color="tool.nrps_enabled ? 'success' : 'neutral'"
                :variant="tool.nrps_enabled ? 'subtle' : 'outline'"
                >NRPS</UBadge
              >
              <UBadge
                :color="tool.ags_enabled ? 'success' : 'neutral'"
                :variant="tool.ags_enabled ? 'subtle' : 'outline'"
                >AGS</UBadge
              >
              <UBadge
                :color="tool.deep_link_uri ? 'success' : 'neutral'"
                :variant="tool.deep_link_uri ? 'subtle' : 'outline'"
                >Deep-Link</UBadge
              >
            </div>
            <dl class="space-y-2">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <KeyValue label="LTI-Deployment-ID" mono class="min-w-0 flex-1">
                  <span class="break-all">{{ tool.id }}</span>
                </KeyValue>
                <UButton
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="ghost"
                  :icon="copiedKey === `dep:${tool.id}` ? 'i-lucide-check' : 'i-lucide-copy'"
                  class="rounded-full"
                  @click="copyText(`dep:${tool.id}`, tool.id)"
                >
                  {{ copiedKey === `dep:${tool.id}` ? 'Kopiert' : 'Kopieren' }}
                </UButton>
              </div>
              <div v-if="tool.client_id" class="flex flex-wrap items-center justify-between gap-2">
                <KeyValue label="Client-ID" mono class="min-w-0 flex-1">
                  <span class="break-all">{{ tool.client_id }}</span>
                </KeyValue>
                <UButton
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="ghost"
                  :icon="copiedKey === `cli:${tool.id}` ? 'i-lucide-check' : 'i-lucide-copy'"
                  class="rounded-full"
                  @click="copyText(`cli:${tool.id}`, tool.client_id)"
                >
                  {{ copiedKey === `cli:${tool.id}` ? 'Kopiert' : 'Kopieren' }}
                </UButton>
              </div>
              <KeyValue
                label="Status"
                :value="tool.active ? 'Für diesen Kurs freigegeben' : 'Nicht freigegeben'"
              />
            </dl>
            <div class="flex flex-wrap items-center gap-2">
              <UButton
                v-if="canManage"
                type="button"
                color="neutral"
                variant="soft"
                @click="emit('openEdit', tool)"
              >
                Registrierung bearbeiten
              </UButton>
              <UButton
                v-if="!readOnly && tool.can_select"
                type="button"
                color="neutral"
                variant="soft"
                :disabled="busy"
                @click="emit('select', tool.id)"
              >
                Material aus Werkzeug auswählen
              </UButton>
              <UButton
                v-if="canManage"
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                :disabled="busy"
                @click="emit('saveAgs', { tool, ags: !tool.ags_enabled })"
              >
                {{ tool.ags_enabled ? 'AGS deaktivieren' : 'AGS aktivieren' }}
              </UButton>
            </div>

            <div
              v-if="canManage"
              class="grid gap-3 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-sm"
            >
              <p class="font-medium">LTI Advantage (RSA-JWK &amp; NRPS)</p>
              <UCheckbox
                :model-value="Boolean(nrpsDrafts[tool.id])"
                :disabled="busy"
                label="Mitgliederliste (NRPS) freigeben"
                @update:model-value="nrpsDrafts[tool.id] = $event === true"
              />
              <div class="grid gap-1">
                <label :for="`lti-jwk-${tool.id}`" class="text-sm font-medium leading-none">
                  Öffentlicher RSA-JWK (JSON, optional)
                </label>
                <UTextarea
                  :id="`lti-jwk-${tool.id}`"
                  :model-value="jwkDrafts[tool.id] ?? ''"
                  :rows="4"
                  class="w-full font-mono text-xs"
                  placeholder='{"kty":"RSA","kid":"key-1","n":"...","e":"AQAB"}'
                  :disabled="busy"
                  @update:model-value="jwkDrafts[tool.id] = String($event ?? '')"
                />
              </div>
              <UButton
                type="button"
                size="sm"
                color="neutral"
                variant="outline"
                class="justify-self-start rounded-full"
                :disabled="busy"
                @click="submitAdvantage(tool)"
              >
                Advantage speichern
              </UButton>
            </div>

            <div
              v-if="canManage"
              class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-sm"
            >
              <label :for="`lti-dl-${tool.id}`" class="text-sm font-medium leading-none">
                Deep-Linking-Selektor-URL (HTTPS, leer zum Entfernen)
              </label>
              <div class="flex flex-wrap items-center gap-2">
                <UInput
                  :id="`lti-dl-${tool.id}`"
                  :model-value="deepLinkDrafts[tool.id] ?? ''"
                  type="url"
                  class="min-w-0 flex-1"
                  placeholder="https://tool.example/deep-link"
                  :disabled="busy"
                  @update:model-value="deepLinkDrafts[tool.id] = String($event ?? '')"
                />
                <UButton
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="busy"
                  @click="submitDeepLink(tool)"
                >
                  Deep-Link speichern
                </UButton>
              </div>
            </div>
            <div
              v-else-if="tool.deep_link_uri"
              class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-sm"
            >
              <KeyValue
                label="Deep-Linking-Selektor-URL"
                :value="tool.deep_link_uri"
                mono
                class="min-w-0 flex-1 break-all"
              />
              <UButton
                type="button"
                size="sm"
                color="neutral"
                variant="ghost"
                :icon="copiedKey === `dl:${tool.id}` ? 'i-lucide-check' : 'i-lucide-copy'"
                class="rounded-full"
                @click="copyText(`dl:${tool.id}`, tool.deep_link_uri)"
              >
                {{ copiedKey === `dl:${tool.id}` ? 'Kopiert' : 'Kopieren' }}
              </UButton>
            </div>

            <UAlert
              v-if="localErrors[tool.id]"
              color="error"
              variant="subtle"
              role="alert"
              :description="localErrors[tool.id]"
            />

            <div
              v-if="(managerRead && tool.ags_enabled) || tool.view_grades"
              class="grid gap-2 rounded-lg border border-hairline p-3 text-sm"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="font-medium">AGS-Bewertungen</span>
                <div class="flex flex-wrap gap-2">
                  <UButton
                    type="button"
                    size="sm"
                    color="neutral"
                    variant="outline"
                    class="rounded-full"
                    :disabled="Boolean(gradesLoading?.[tool.id])"
                    @click="emit('loadGrades', { toolId: tool.id, after: null })"
                  >
                    {{ gradesLoading?.[tool.id] ? 'Lädt …' : 'Bewertungen laden' }}
                  </UButton>
                  <UButton
                    v-if="gradesHasMore?.[tool.id] && gradesByTool?.[tool.id]?.length"
                    type="button"
                    size="sm"
                    color="neutral"
                    variant="ghost"
                    class="rounded-full"
                    :disabled="Boolean(gradesLoading?.[tool.id])"
                    @click="
                      emit('loadGrades', {
                        toolId: tool.id,
                        after: gradesByTool[tool.id]!.at(-1)?.id ?? null,
                      })
                    "
                  >
                    Weitere laden
                  </UButton>
                  <ExportButton
                    v-if="gradesByTool?.[tool.id]?.length"
                    format="csv"
                    @click="exportAgsCsv(tool)"
                  >
                    CSV
                  </ExportButton>
                </div>
              </div>
              <p v-if="gradesByTool?.[tool.id] && !gradesByTool[tool.id]!.length" class="text-xs text-muted">
                Keine AGS-Bewertungen vorhanden.
              </p>
              <ul v-else-if="gradesByTool?.[tool.id]?.length" class="divide-y divide-hairline text-xs">
                <li v-for="item in gradesByTool[tool.id]" :key="item.id" class="grid gap-1 py-2">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <strong>{{ item.label }}</strong>
                    <span class="tabular-nums text-muted">
                      {{ item.graded }} bewertet · max. {{ item.maximum }}
                    </span>
                  </div>
                  <ul v-if="item.results.length" class="space-y-0.5 ps-3 text-muted">
                    <li v-for="res in item.results" :key="res.subject_id" class="tabular-nums">
                      {{ res.name }}: {{ res.score ?? '—' }} ({{ res.grading_progress }})
                    </li>
                  </ul>
                </li>
              </ul>
            </div>

            <ul v-if="!readOnly && tool.can_withdraw && tool.links?.length" class="space-y-1">
              <li v-for="link in tool.links" :key="link.id">
                <UButton
                  type="button"
                  color="neutral"
                  variant="ghost"
                  size="sm"
                  :disabled="busy"
                  @click="emit('withdraw', link)"
                >
                  {{ link.title }} ausblenden
                </UButton>
              </li>
            </ul>
          </div>
        </PortalDisclosure>
      </div>

      <UCard
        v-if="managerRead"
        :class="portalCardClass({ accent: 'lilac' })"
        :ui="{ body: 'grid gap-3 p-4 text-sm' }"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display font-semibold">xAPI-Überwachung &amp; Statements</h3>
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="xapiMonitorLoading"
            @click="emit('loadXapiMonitor')"
          >
            {{ xapiMonitorLoading ? 'Lädt …' : 'Zustellstatus laden' }}
          </UButton>
        </div>
        <p v-if="xapiMonitor === null" class="text-xs text-muted">
          Noch kein xAPI-Zustellstatus für diesen Kurs gemeldet.
        </p>
        <dl v-else-if="xapiMonitor" class="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
          <KeyValue label="Übermittelt" :value="String(xapiMonitor.submitted)" />
          <KeyValue label="Wiederholungen" :value="String(xapiMonitor.retries)" />
          <KeyValue
            label="Gemeldet am"
            :value="xapiMonitor.reported_at ? formatDateTimeDe(xapiMonitor.reported_at) : '—'"
          />
          <KeyValue label="Fehler" :value="xapiMonitor.failure || 'Keiner'" />
        </dl>

        <div class="flex flex-wrap items-center gap-1.5 border-t border-hairline pt-3">
          <span class="text-xs text-muted">Zeitraum:</span>
          <UButton
            v-for="preset in xapiPresets"
            :key="preset.label"
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="h-7 min-h-7 rounded-full px-2.5 text-xs"
            @click="applyXapiPreset(preset.hours)"
          >
            {{ preset.label }}
          </UButton>
        </div>
        <form class="grid gap-2 sm:grid-cols-3 sm:items-end" @submit.prevent="submitXapiWindow">
          <div class="grid gap-1">
            <label for="xapi-from" class="text-sm font-medium leading-none">Von (lokale Zeit)</label>
            <UInput id="xapi-from" v-model="xapiFrom" type="datetime-local" required class="w-full" />
          </div>
          <div class="grid gap-1">
            <label for="xapi-until" class="text-sm font-medium leading-none">Bis (lokale Zeit)</label>
            <UInput id="xapi-until" v-model="xapiUntil" type="datetime-local" required class="w-full" />
          </div>
          <UButton
            type="submit"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="xapiStatementsLoading"
          >
            {{ xapiStatementsLoading ? 'Lädt …' : 'Statements laden' }}
          </UButton>
        </form>
        <UAlert v-if="xapiError" color="error" variant="subtle" role="alert" :description="xapiError" />
        <template v-if="xapiStatements && filteredXapiPreview">
          <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center">
            <SearchField
              v-model="xapiFilter"
              label="xAPI-Statements filtern"
              placeholder="Akteur, Verb, Objekt oder ID"
            />
            <div class="flex flex-wrap gap-2">
              <ExportButton format="csv" :disabled="!filteredXapiStatements.length" @click="exportXapiCsv">
                CSV
              </ExportButton>
              <ExportButton format="json" :disabled="!filteredXapiStatements.length" @click="exportXapiJson">
                JSON
              </ExportButton>
            </div>
          </div>
          <JsonPreview
            :label="`xAPI ${filteredXapiPreview.xapi_version} (${filteredXapiPreview.statements.length} von ${xapiStatements.statements.length} Statements)`"
            :value="filteredXapiPreview"
          />
        </template>
      </UCard>
    </div>
  </PortalDisclosure>
</template>
