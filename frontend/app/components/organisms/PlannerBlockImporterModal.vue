<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { z } from 'zod'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PlannerBlockImportsTab from '~/components/organisms/PlannerBlockImportsTab.vue'
import PlannerBlockTemplatesTab from '~/components/organisms/PlannerBlockTemplatesTab.vue'
import {
  blockStatusLabels,
  filterReusableTemplates,
  filterTrainingBlockImports,
  formatBlockDuration,
  plannerBlockErrorMessage,
  sessionsToSlotDrafts,
  validateBlockImportPackageJson,
  type PlannerBlockImporterHandlers,
  type PlannerBlockInsertPayload,
  type TrainingBlockImportPreview,
  type TrainingBlockListItem,
  type TrainingBlockReviewDetail,
} from '~/lib/planner-blocks'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import { templateName, type CourseTemplate } from '~/lib/template-library'

const props = withDefaults(
  defineProps<{
    organisationId?: string
    timeZone?: string
    templates?: readonly CourseTemplate[]
    companies?: readonly { id: string; name: string }[]
    handlers?: PlannerBlockImporterHandlers
    allowTemplateInsert?: boolean
  }>(),
  {
    organisationId: '',
    timeZone: '',
    templates: () => [],
    companies: () => [],
    handlers: undefined,
    allowTemplateInsert: true,
  },
)

const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ insert: [payload: PlannerBlockInsertPayload] }>()

const activeTab = ref<'templates' | 'review' | 'imports'>('templates')
const templateQuery = ref('')
const importedOnly = ref(false)
const selectedTemplateId = ref('')
const insertMode = ref<'replace' | 'append'>('replace')
const orgSelection = ref('')
const jobIdInput = ref('')
const detailLoading = ref(false)
const detailError = ref('')
const selectedDetail = ref<TrainingBlockReviewDetail | null>(null)
const importsLoading = ref(false)
const importsError = ref('')
const importsQuery = ref('')
const importsList = ref<TrainingBlockListItem[]>([])
const packageJson = ref('')
const previewLoading = ref(false)
const previewError = ref('')
const previewResult = ref<TrainingBlockImportPreview | null>(null)
const commitLoading = ref(false)
const commitNotice = ref('')

const effectiveOrgId = computed(() => props.organisationId || orgSelection.value)
const companyItems = computed<PortalSelectItem[]>(() => [
  selectItem('Organisation auswählen', ''),
  ...props.companies.map((c) => selectItem(c.name, c.id)),
])
const tabItems = [
  { label: 'Vorlagen-Bausteine', value: 'templates', icon: 'i-lucide-layers' },
  { label: 'Baustein prüfen', value: 'review', icon: 'i-lucide-search-check' },
  { label: 'Imports & Paket', value: 'imports', icon: 'i-lucide-package-plus' },
]
const insertModeItems = [selectItem('Termine ersetzen', 'replace'), selectItem('Termine anhängen', 'append')]
const filteredTemplates = computed(() =>
  filterReusableTemplates(props.templates, templateQuery.value, importedOnly.value),
)
const selectedTemplate = computed(
  () =>
    filteredTemplates.value.find((t) => t.id === selectedTemplateId.value) ??
    props.templates.find((t) => t.id === selectedTemplateId.value) ??
    null,
)
const filteredImports = computed(() => filterTrainingBlockImports(importsList.value, importsQuery.value))

watch(open, (isOpen) => {
  if (!isOpen) return
  if (!props.allowTemplateInsert && activeTab.value === 'templates') activeTab.value = 'review'
  if (props.organisationId) orgSelection.value = props.organisationId
  detailError.value = previewError.value = commitNotice.value = ''
})

watch(effectiveOrgId, () => {
  importsList.value = []
  previewResult.value = null
  importsError.value = previewError.value = commitNotice.value = ''
})

async function loadBlockDetail(jobIdRaw: string) {
  detailError.value = ''
  selectedDetail.value = null
  if (!props.handlers?.loadDetail) {
    detailError.value = 'Live-Abruf für training_block_review ist in dieser Ansicht nicht verbunden.'
    return
  }
  const parsed = z.uuid().safeParse(jobIdRaw.trim())
  if (!parsed.success) {
    detailError.value = 'Bitte eine gültige Job-UUID eingeben.'
    return
  }
  detailLoading.value = true
  try {
    const detail = await props.handlers.loadDetail(parsed.data)
    if (!detail) detailError.value = 'Kein Trainingsbaustein zu dieser Job-ID gefunden.'
    else selectedDetail.value = detail
  } catch (reason) {
    detailError.value = plannerBlockErrorMessage(reason)
  } finally {
    detailLoading.value = false
  }
}

async function loadOrgImports() {
  importsError.value = ''
  if (!props.handlers?.loadImports) {
    importsError.value = 'Live-Abruf für list_training_block_imports ist in dieser Ansicht nicht verbunden.'
    return
  }
  if (!effectiveOrgId.value) {
    importsError.value = 'Bitte zuerst eine Organisation auswählen.'
    return
  }
  importsLoading.value = true
  try {
    importsList.value = await props.handlers.loadImports(effectiveOrgId.value)
  } catch (reason) {
    importsError.value = plannerBlockErrorMessage(reason)
  } finally {
    importsLoading.value = false
  }
}

async function inspectImportRow(item: TrainingBlockListItem) {
  jobIdInput.value = item.job_id
  activeTab.value = 'review'
  await loadBlockDetail(item.job_id)
}

async function runPreview() {
  previewError.value = commitNotice.value = ''
  previewResult.value = null
  if (!props.handlers?.previewPackage) {
    previewError.value = 'Paket-Vorschau ist in dieser Ansicht nicht verbunden.'
    return
  }
  if (!effectiveOrgId.value) {
    previewError.value = 'Bitte zuerst eine Organisation auswählen.'
    return
  }
  previewLoading.value = true
  try {
    const pkg = validateBlockImportPackageJson(packageJson.value)
    previewResult.value = await props.handlers.previewPackage(effectiveOrgId.value, pkg)
  } catch (reason) {
    previewError.value = plannerBlockErrorMessage(reason)
  } finally {
    previewLoading.value = false
  }
}

async function runCommitImport() {
  if (!previewResult.value || !props.handlers?.importPackage || !effectiveOrgId.value) return
  previewError.value = commitNotice.value = ''
  commitLoading.value = true
  try {
    const pkg = validateBlockImportPackageJson(packageJson.value)
    const receipt = await props.handlers.importPackage(
      effectiveOrgId.value,
      pkg,
      previewResult.value.review_token,
    )
    previewResult.value = receipt
    commitNotice.value = `${receipt.imported ?? 0} Trainingsbaustein(e) importiert.`
    if (props.handlers.loadImports) {
      importsList.value = await props.handlers
        .loadImports(effectiveOrgId.value)
        .catch(() => importsList.value)
    }
  } catch (reason) {
    previewError.value = plannerBlockErrorMessage(reason)
  } finally {
    commitLoading.value = false
  }
}

function insertSelectedTemplate() {
  if (!selectedTemplate.value) return
  emit('insert', {
    source: 'template',
    templateId: selectedTemplate.value.id,
    title: templateName(selectedTemplate.value),
    slots: [],
    mode: insertMode.value,
  })
  open.value = false
}

function insertSelectedDetail() {
  const detail = selectedDetail.value
  if (!detail) return
  emit('insert', {
    source: 'block_review',
    jobId: detail.job_id,
    title: detail.title ?? undefined,
    delivery: detail.delivery_type ?? undefined,
    venue: detail.location ?? undefined,
    slots: sessionsToSlotDrafts(detail.sessions, props.timeZone || undefined),
    mode: insertMode.value,
  })
  open.value = false
}
</script>

<template>
  <UModal
    v-model:open="open"
    title="Trainingsbaustein importieren"
    description="Wiederverwendbare Vorlagen, geprüfte Baustein-Termine oder Importpakete (Schema v2) übernehmen."
    :ui="{
      content: 'max-h-[90dvh] w-[min(56rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
  >
    <template #body>
      <div class="grid gap-4 text-sm">
        <UTabs v-model="activeTab" :items="tabItems" value-key="value" :content="false" />

        <PlannerBlockTemplatesTab
          v-if="activeTab === 'templates'"
          v-model:query="templateQuery"
          v-model:imported-only="importedOnly"
          v-model:selected-id="selectedTemplateId"
          :templates="filteredTemplates"
          :selected-template="selectedTemplate"
          @insert="insertSelectedTemplate"
        />

        <template v-else-if="activeTab === 'review'">
          <UAlert
            v-if="!handlers?.loadDetail"
            color="neutral"
            variant="subtle"
            icon="i-lucide-info"
            description="Der Live-Abruf (training_block_review) wird in dieser Ansicht nicht übergeben."
          />
          <div class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
            <FieldLabel label="Baustein Job-ID (UUID)">
              <UInput
                v-model="jobIdInput"
                placeholder="z. B. 1dfa270d-07b9-4bdb-92d8-68d940d7272b"
                class="w-full"
              />
            </FieldLabel>
            <UButton
              type="button"
              color="primary"
              variant="soft"
              icon="i-lucide-search"
              class="rounded-full"
              :loading="detailLoading"
              :disabled="!handlers?.loadDetail || !jobIdInput.trim()"
              @click="void loadBlockDetail(jobIdInput)"
            >
              Prüfen
            </UButton>
          </div>
          <UAlert v-if="detailError" color="error" variant="subtle" role="alert" :description="detailError" />
          <UCard
            v-if="selectedDetail"
            variant="subtle"
            class="rounded-xl border border-hairline bg-elevated"
            :ui="{ body: 'grid gap-3 p-4 text-xs' }"
          >
            <div class="flex flex-wrap items-start justify-between gap-2">
              <div>
                <p class="text-sm font-semibold text-default">
                  {{ selectedDetail.title || selectedDetail.code || 'Trainingsbaustein' }}
                </p>
                <p class="text-muted tabular-nums">
                  {{ selectedDetail.sessions.length }} Termin(e) ·
                  {{ formatBlockDuration(selectedDetail.scheduled_minutes) }} ·
                  {{ selectedDetail.delivery_type === 'onsite' ? 'Vor Ort' : 'Online' }}
                  <span v-if="selectedDetail.location"> · {{ selectedDetail.location }}</span>
                </p>
              </div>
              <div class="flex flex-wrap gap-1.5">
                <UBadge color="neutral" variant="subtle" size="sm">
                  {{ blockStatusLabels[selectedDetail.status] ?? selectedDetail.status }}
                </UBadge>
                <UBadge v-if="selectedDetail.provisional" color="warning" variant="subtle" size="sm">
                  Unter Vorbehalt
                </UBadge>
              </div>
            </div>
            <p v-if="selectedDetail.description" class="text-default">{{ selectedDetail.description }}</p>
            <ul
              v-if="selectedDetail.sessions.length"
              class="grid gap-1 border-t border-hairline pt-2 tabular-nums"
            >
              <li v-for="(slot, idx) in selectedDetail.sessions.slice(0, 12)" :key="idx" class="text-muted">
                {{ slot.starts_at }} – {{ slot.ends_at }}
              </li>
              <li v-if="selectedDetail.sessions.length > 12" class="text-muted">
                + {{ selectedDetail.sessions.length - 12 }} weitere Termine
              </li>
            </ul>
            <div class="flex flex-wrap items-end justify-between gap-3 border-t border-hairline pt-2.5">
              <FieldLabel label="Übernahme in Zeitplan" class="min-w-44">
                <USelect
                  :model-value="insertMode"
                  :items="insertModeItems"
                  value-key="value"
                  label-key="label"
                  class="w-full"
                  @update:model-value="(v) => (v === 'replace' || v === 'append') && (insertMode = v)"
                />
              </FieldLabel>
              <UButton
                type="button"
                color="primary"
                variant="solid"
                size="sm"
                icon="i-lucide-calendar-plus"
                class="rounded-full"
                :disabled="!selectedDetail.sessions.length"
                @click="insertSelectedDetail"
              >
                Termine übernehmen
              </UButton>
            </div>
          </UCard>
        </template>

        <PlannerBlockImportsTab
          v-else
          v-model:org-selection="orgSelection"
          v-model:imports-query="importsQuery"
          v-model:package-json="packageJson"
          :show-org-select="!organisationId && companies.length > 0"
          :company-items="companyItems"
          :effective-org-id="effectiveOrgId"
          :imports="filteredImports"
          :imports-loading="importsLoading"
          :imports-error="importsError"
          :can-load-imports="Boolean(handlers?.loadImports)"
          :can-preview="Boolean(handlers?.previewPackage)"
          :can-commit="Boolean(handlers?.importPackage)"
          :preview-loading="previewLoading"
          :preview-error="previewError"
          :preview-result="previewResult"
          :commit-loading="commitLoading"
          :commit-notice="commitNotice"
          @load-imports="void loadOrgImports()"
          @inspect-import="(item) => void inspectImportRow(item)"
          @preview="void runPreview()"
          @commit="void runCommitImport()"
        />
      </div>
    </template>
  </UModal>
</template>
