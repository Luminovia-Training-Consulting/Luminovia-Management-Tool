<script setup lang="ts">
import { Check, Copy } from 'lucide-vue-next'
import { computed, defineAsyncComponent, reactive, ref, watch } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import JsonPreview from '~/components/atoms/JsonPreview.vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import StatusNotice from '~/components/atoms/StatusNotice.vue'
const LtiToolForm = defineAsyncComponent(() => import('~/components/organisms/LtiToolForm.vue'))
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Input from '~/components/ui/Input.vue'
import Label from '~/components/ui/Label.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
import type {
  LtiAgsGradeLineItem,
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

const props = defineProps<{
  tools: LtiTool[]
  openTools: Record<string, boolean>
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
}>()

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
}>()

const copiedKey = ref('')
const jwkDrafts = reactive<Record<string, string>>({})
const nrpsDrafts = reactive<Record<string, boolean>>({})
const deepLinkDrafts = reactive<Record<string, string>>({})
const localErrors = reactive<Record<string, string>>({})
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
    for (const tool of list) {
      if (jwkDrafts[tool.id] === undefined) {
        jwkDrafts[tool.id] = tool.tool_public_key ? JSON.stringify(tool.tool_public_key, null, 2) : ''
      }
      if (nrpsDrafts[tool.id] === undefined) {
        nrpsDrafts[tool.id] = Boolean(tool.nrps_enabled)
      }
      if (deepLinkDrafts[tool.id] === undefined) {
        deepLinkDrafts[tool.id] = tool.deep_link_uri ?? ''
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

function submitAdvantage(tool: LtiTool) {
  localErrors[tool.id] = ''
  const raw = (jwkDrafts[tool.id] ?? '').trim()
  let parsedKey: JsonWebKey | null = null
  if (raw) {
    try {
      const candidate: unknown = JSON.parse(raw)
      if (!candidate || typeof candidate !== 'object' || Array.isArray(candidate)) {
        throw new Error('invalid')
      }
      parsedKey = candidate as JsonWebKey
    } catch {
      localErrors[tool.id] = 'Öffentlicher RSA-JWK ist kein gültiges JSON-Objekt.'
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
  <Disclosure v-model:open="manageOpen" label="Lernwerkzeuge verwalten">
    <div class="space-y-4">
      <Card v-if="platformConfig" accent="blue" class="grid gap-3 rounded-xl p-4 text-sm">
        <h3 class="font-display font-semibold">Plattform-Konfiguration (LTI 1.3)</h3>
        <div class="grid gap-2">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <KeyValue
              label="Issuer / API-Basis"
              :value="platformConfig.issuer || '—'"
              mono
              class="min-w-0 flex-1 break-all"
            />
            <Button
              v-if="platformConfig.issuer"
              type="button"
              size="sm"
              variant="ghost"
              shape="pill"
              @click="copyText('issuer', platformConfig.issuer)"
            >
              <Check v-if="copiedKey === 'issuer'" class="size-3.5" aria-hidden="true" />
              <Copy v-else class="size-3.5" aria-hidden="true" />
              {{ copiedKey === 'issuer' ? 'Kopiert' : 'Kopieren' }}
            </Button>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <KeyValue
              label="OIDC-Autorisierungs-URL"
              :value="platformConfig.oidcUrl"
              mono
              class="min-w-0 flex-1 break-all"
            />
            <Button
              type="button"
              size="sm"
              variant="ghost"
              shape="pill"
              @click="copyText('oidc', platformConfig.oidcUrl)"
            >
              <Check v-if="copiedKey === 'oidc'" class="size-3.5" aria-hidden="true" />
              <Copy v-else class="size-3.5" aria-hidden="true" />
              {{ copiedKey === 'oidc' ? 'Kopiert' : 'Kopieren' }}
            </Button>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <KeyValue
              label="JWKS-URL"
              :value="platformConfig.jwksUrl || '—'"
              mono
              class="min-w-0 flex-1 break-all"
            />
            <Button
              v-if="platformConfig.jwksUrl"
              type="button"
              size="sm"
              variant="ghost"
              shape="pill"
              @click="copyText('jwks', platformConfig.jwksUrl)"
            >
              <Check v-if="copiedKey === 'jwks'" class="size-3.5" aria-hidden="true" />
              <Copy v-else class="size-3.5" aria-hidden="true" />
              {{ copiedKey === 'jwks' ? 'Kopiert' : 'Kopieren' }}
            </Button>
          </div>
        </div>
      </Card>

      <Button type="button" variant="secondary" @click="emit('openNew')"> Lernwerkzeug registrieren </Button>

      <Dialog
        v-if="editing !== undefined"
        :open="editing !== undefined"
        :title="editing ? `Lernwerkzeug bearbeiten: ${editing.title}` : 'Lernwerkzeug registrieren'"
        class="max-h-[92dvh] w-[min(46rem,calc(100%-2rem))]"
        @update:open="!$event && !saving && emit('cancel')"
      >
        <LtiToolForm
          :key="editingId"
          :tool="editing"
          :busy="saving"
          :error="formError"
          @save="emit('save', $event)"
          @cancel="emit('cancel')"
        />
      </Dialog>

      <div v-if="tools.length" class="space-y-3">
        <Disclosure
          v-for="tool in tools"
          :key="tool.id"
          :open="Boolean(openTools[tool.id])"
          :label="`Einstellungen für ${tool.title}`"
          @update:open="emit('toggleTool', tool.id, $event)"
        >
          <div class="space-y-4">
            <div class="flex flex-wrap gap-2">
              <Badge :variant="tool.nrps_enabled ? 'success' : 'outline'">NRPS</Badge>
              <Badge :variant="tool.ags_enabled ? 'success' : 'outline'">AGS</Badge>
              <Badge :variant="tool.deep_link_uri ? 'success' : 'outline'">Deep-Link</Badge>
            </div>
            <dl class="space-y-2">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <KeyValue label="LTI-Deployment-ID" mono class="min-w-0 flex-1">
                  <span class="break-all">{{ tool.id }}</span>
                </KeyValue>
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  shape="pill"
                  @click="copyText(`dep:${tool.id}`, tool.id)"
                >
                  <Check v-if="copiedKey === `dep:${tool.id}`" class="size-3.5" aria-hidden="true" />
                  <Copy v-else class="size-3.5" aria-hidden="true" />
                  {{ copiedKey === `dep:${tool.id}` ? 'Kopiert' : 'Kopieren' }}
                </Button>
              </div>
              <div v-if="tool.client_id" class="flex flex-wrap items-center justify-between gap-2">
                <KeyValue label="Client-ID" mono class="min-w-0 flex-1">
                  <span class="break-all">{{ tool.client_id }}</span>
                </KeyValue>
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  shape="pill"
                  @click="copyText(`cli:${tool.id}`, tool.client_id)"
                >
                  <Check v-if="copiedKey === `cli:${tool.id}`" class="size-3.5" aria-hidden="true" />
                  <Copy v-else class="size-3.5" aria-hidden="true" />
                  {{ copiedKey === `cli:${tool.id}` ? 'Kopiert' : 'Kopieren' }}
                </Button>
              </div>
              <KeyValue
                label="Status"
                :value="tool.active ? 'Für diesen Kurs freigegeben' : 'Nicht freigegeben'"
              />
            </dl>
            <div class="flex flex-wrap items-center gap-2">
              <Button type="button" variant="secondary" @click="emit('openEdit', tool)">
                Registrierung bearbeiten
              </Button>
              <Button
                v-if="tool.can_select"
                type="button"
                variant="secondary"
                :disabled="busy"
                @click="emit('select', tool.id)"
              >
                Material aus Werkzeug auswählen
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                shape="pill"
                :disabled="busy"
                @click="emit('saveAgs', { tool, ags: !tool.ags_enabled })"
              >
                {{ tool.ags_enabled ? 'AGS deaktivieren' : 'AGS aktivieren' }}
              </Button>
            </div>

            <div class="grid gap-3 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-sm">
              <p class="font-medium">LTI Advantage (RSA-JWK &amp; NRPS)</p>
              <Checkbox
                :model-value="Boolean(nrpsDrafts[tool.id])"
                :disabled="busy"
                @update:model-value="nrpsDrafts[tool.id] = Boolean($event)"
              >
                Mitgliederliste (NRPS) freigeben
              </Checkbox>
              <div class="grid gap-1">
                <Label :for="`lti-jwk-${tool.id}`">Öffentlicher RSA-JWK (JSON, optional)</Label>
                <Textarea
                  :id="`lti-jwk-${tool.id}`"
                  :model-value="jwkDrafts[tool.id] ?? ''"
                  rows="4"
                  class="font-mono text-xs"
                  placeholder='{"kty":"RSA","kid":"key-1","n":"...","e":"AQAB"}'
                  :disabled="busy"
                  @update:model-value="jwkDrafts[tool.id] = $event ?? ''"
                />
              </div>
              <Button
                type="button"
                size="sm"
                variant="outline"
                shape="pill"
                class="justify-self-start"
                :disabled="busy"
                @click="submitAdvantage(tool)"
              >
                Advantage speichern
              </Button>
            </div>

            <div class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-sm">
              <Label :for="`lti-dl-${tool.id}`">Deep-Linking-Selektor-URL (HTTPS, leer zum Entfernen)</Label>
              <div class="flex flex-wrap items-center gap-2">
                <Input
                  :id="`lti-dl-${tool.id}`"
                  :model-value="deepLinkDrafts[tool.id] ?? ''"
                  type="url"
                  class="min-w-0 flex-1"
                  placeholder="https://tool.example/deep-link"
                  :disabled="busy"
                  @update:model-value="deepLinkDrafts[tool.id] = $event ?? ''"
                />
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  shape="pill"
                  :disabled="busy"
                  @click="submitDeepLink(tool)"
                >
                  Deep-Link speichern
                </Button>
              </div>
            </div>

            <StatusNotice v-if="localErrors[tool.id]" tone="destructive" role="alert">
              {{ localErrors[tool.id] }}
            </StatusNotice>

            <div
              v-if="tool.ags_enabled || tool.view_grades"
              class="grid gap-2 rounded-lg border border-hairline p-3 text-sm"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="font-medium">AGS-Bewertungen</span>
                <div class="flex flex-wrap gap-2">
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    shape="pill"
                    :disabled="Boolean(gradesLoading?.[tool.id])"
                    @click="emit('loadGrades', { toolId: tool.id, after: null })"
                  >
                    {{ gradesLoading?.[tool.id] ? 'Lädt …' : 'Bewertungen laden' }}
                  </Button>
                  <Button
                    v-if="gradesHasMore?.[tool.id] && gradesByTool?.[tool.id]?.length"
                    type="button"
                    size="sm"
                    variant="ghost"
                    shape="pill"
                    :disabled="Boolean(gradesLoading?.[tool.id])"
                    @click="
                      emit('loadGrades', {
                        toolId: tool.id,
                        after: gradesByTool[tool.id]!.at(-1)?.id ?? null,
                      })
                    "
                  >
                    Weitere laden
                  </Button>
                  <ExportButton
                    v-if="gradesByTool?.[tool.id]?.length"
                    format="csv"
                    @click="exportAgsCsv(tool)"
                  >
                    CSV
                  </ExportButton>
                </div>
              </div>
              <p
                v-if="gradesByTool?.[tool.id] && !gradesByTool[tool.id]!.length"
                class="text-xs text-muted-foreground"
              >
                Keine AGS-Bewertungen vorhanden.
              </p>
              <ul v-else-if="gradesByTool?.[tool.id]?.length" class="divide-y divide-hairline text-xs">
                <li v-for="item in gradesByTool[tool.id]" :key="item.id" class="grid gap-1 py-2">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <strong>{{ item.label }}</strong>
                    <span class="tabular-nums text-muted-foreground">
                      {{ item.graded }} bewertet · max. {{ item.maximum }}
                    </span>
                  </div>
                  <ul v-if="item.results.length" class="space-y-0.5 ps-3 text-muted-foreground">
                    <li v-for="res in item.results" :key="res.subject_id" class="tabular-nums">
                      {{ res.name }}: {{ res.score ?? '—' }} ({{ res.grading_progress }})
                    </li>
                  </ul>
                </li>
              </ul>
            </div>

            <ul v-if="tool.can_withdraw && tool.links?.length" class="space-y-1">
              <li v-for="link in tool.links" :key="link.id">
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  :disabled="busy"
                  @click="emit('withdraw', link)"
                >
                  {{ link.title }} ausblenden
                </Button>
              </li>
            </ul>
          </div>
        </Disclosure>
      </div>

      <Card accent="lilac" class="grid gap-3 rounded-xl p-4 text-sm">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display font-semibold">xAPI-Überwachung &amp; Statements</h3>
          <Button
            type="button"
            size="sm"
            variant="outline"
            shape="pill"
            :disabled="xapiMonitorLoading"
            @click="emit('loadXapiMonitor')"
          >
            {{ xapiMonitorLoading ? 'Lädt …' : 'Zustellstatus laden' }}
          </Button>
        </div>
        <p v-if="xapiMonitor === null" class="text-xs text-muted-foreground">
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
          <span class="text-xs text-muted-foreground">Zeitraum:</span>
          <Button
            v-for="preset in xapiPresets"
            :key="preset.label"
            type="button"
            size="sm"
            variant="outline"
            shape="pill"
            class="h-7 px-2.5 text-xs"
            @click="applyXapiPreset(preset.hours)"
          >
            {{ preset.label }}
          </Button>
        </div>
        <form class="grid gap-2 sm:grid-cols-3 sm:items-end" @submit.prevent="submitXapiWindow">
          <div class="grid gap-1">
            <Label for="xapi-from">Von (lokale Zeit)</Label>
            <Input id="xapi-from" v-model="xapiFrom" type="datetime-local" required />
          </div>
          <div class="grid gap-1">
            <Label for="xapi-until">Bis (lokale Zeit)</Label>
            <Input id="xapi-until" v-model="xapiUntil" type="datetime-local" required />
          </div>
          <Button type="submit" size="sm" variant="outline" shape="pill" :disabled="xapiStatementsLoading">
            {{ xapiStatementsLoading ? 'Lädt …' : 'Statements laden' }}
          </Button>
        </form>
        <StatusNotice v-if="xapiError" tone="destructive" role="alert">{{ xapiError }}</StatusNotice>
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
      </Card>
    </div>
  </Disclosure>
</template>
