<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import CourseLtiPlatformCard from '~/components/organisms/CourseLtiPlatformCard.vue'
import CourseLtiToolCard from '~/components/organisms/CourseLtiToolCard.vue'
import CourseLtiXapiCard from '~/components/organisms/CourseLtiXapiCard.vue'
import { useCourseLtiToolSettings } from '~/composables/courses/useCourseLtiToolSettings'
import type {
  LtiAgsGradeLineItem,
  LtiDynamicRegistrationDraft,
  LtiTool,
  LtiToolDraft,
  XapiDeliveryMonitor,
  XapiStatementsResult,
} from '~/lib/lti'

const LtiToolForm = defineAsyncComponent(() => import('~/components/organisms/LtiToolForm.vue'))
const CourseLtiDynamicRegistration = defineAsyncComponent(
  () => import('~/components/organisms/CourseLtiDynamicRegistration.vue'),
)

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

const {
  copiedKey,
  jwkDrafts,
  nrpsDrafts,
  deepLinkDrafts,
  localErrors,
  xapiFrom,
  xapiUntil,
  xapiError,
  xapiFilter,
  applyXapiPreset,
  filteredXapiStatements,
  filteredXapiPreview,
  exportXapiJson,
  exportXapiCsv,
  exportAgsCsv,
  copyText,
  submitAdvantage,
  submitDeepLink,
  submitXapiWindow,
} = useCourseLtiToolSettings({
  tools: () => props.tools,
  gradesByTool: () => props.gradesByTool,
  xapiStatements: () => props.xapiStatements,
  onSaveAdvantage: (payload) => emit('saveAdvantage', payload),
  onSaveDeepLink: (payload) => emit('saveDeepLink', payload),
  onLoadXapiStatements: (payload) => emit('loadXapiStatements', payload),
})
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
      <CourseLtiPlatformCard
        v-if="managerRead && platformConfig"
        :platform-config="platformConfig"
        :copied-key="copiedKey"
        @copy="copyText"
      />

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
        <CourseLtiToolCard
          v-for="tool in visibleTools"
          :key="tool.id"
          :tool="tool"
          :open="Boolean(openTools[tool.id])"
          :can-manage="canManage"
          :manager-read="managerRead"
          :read-only="readOnly"
          :busy="busy"
          :copied-key="copiedKey"
          :nrps-draft="Boolean(nrpsDrafts[tool.id])"
          :jwk-draft="jwkDrafts[tool.id] ?? ''"
          :deep-link-draft="deepLinkDrafts[tool.id] ?? ''"
          :local-error="localErrors[tool.id] ?? ''"
          :grades="gradesByTool?.[tool.id]"
          :grades-has-more="Boolean(gradesHasMore?.[tool.id])"
          :grades-loading="Boolean(gradesLoading?.[tool.id])"
          @update:open="emit('toggleTool', tool.id, $event)"
          @update:nrps-draft="nrpsDrafts[tool.id] = $event"
          @update:jwk-draft="jwkDrafts[tool.id] = $event"
          @update:deep-link-draft="deepLinkDrafts[tool.id] = $event"
          @copy="copyText"
          @open-edit="emit('openEdit', tool)"
          @select="emit('select', tool.id)"
          @toggle-ags="emit('saveAgs', { tool, ags: !tool.ags_enabled })"
          @submit-advantage="submitAdvantage(tool)"
          @submit-deep-link="submitDeepLink(tool)"
          @load-grades="emit('loadGrades', { toolId: tool.id, after: $event })"
          @export-ags-csv="exportAgsCsv(tool)"
          @withdraw="emit('withdraw', $event)"
        />
      </div>

      <CourseLtiXapiCard
        v-if="managerRead"
        v-model:from="xapiFrom"
        v-model:until="xapiUntil"
        v-model:filter="xapiFilter"
        :xapi-monitor="xapiMonitor"
        :xapi-monitor-loading="Boolean(xapiMonitorLoading)"
        :xapi-statements="xapiStatements"
        :xapi-statements-loading="Boolean(xapiStatementsLoading)"
        :xapi-error="xapiError"
        :filtered-xapi-count="filteredXapiStatements.length"
        :filtered-xapi-preview="filteredXapiPreview"
        @load-monitor="emit('loadXapiMonitor')"
        @apply-preset="applyXapiPreset"
        @submit-window="submitXapiWindow"
        @export-csv="exportXapiCsv"
        @export-json="exportXapiJson"
      />
    </div>
  </PortalDisclosure>
</template>
