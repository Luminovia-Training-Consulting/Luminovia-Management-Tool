<script setup lang="ts">
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import {
  blockDecisionLabels,
  blockWarningLabels,
  formatBlockDuration,
  type TrainingBlockImportPreview,
  type TrainingBlockListItem,
} from '~/lib/planner-blocks'
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

defineProps<{
  showOrgSelect: boolean
  companyItems: PortalSelectItem[]
  effectiveOrgId: string
  imports: readonly TrainingBlockListItem[]
  importsLoading: boolean
  importsError: string
  canLoadImports: boolean
  canPreview: boolean
  canCommit: boolean
  previewLoading: boolean
  previewError: string
  previewResult: TrainingBlockImportPreview | null
  commitLoading: boolean
  commitNotice: string
}>()

const orgSelection = defineModel<string>('orgSelection', { required: true })
const importsQuery = defineModel<string>('importsQuery', { required: true })
const packageJson = defineModel<string>('packageJson', { required: true })

const emit = defineEmits<{
  loadImports: []
  inspectImport: [item: TrainingBlockListItem]
  preview: []
  commit: []
}>()
</script>

<template>
  <div class="grid gap-4">
    <FieldLabel v-if="showOrgSelect" label="Organisation">
      <USelect
        :model-value="toSelectValue(orgSelection)"
        :items="companyItems"
        value-key="value"
        label-key="label"
        class="w-full"
        @update:model-value="(v) => (orgSelection = fromSelectValue(v))"
      />
    </FieldLabel>
    <div class="grid gap-2">
      <div class="flex flex-wrap items-end justify-between gap-2">
        <SearchField
          v-model="importsQuery"
          label="Importierte Bausteine"
          placeholder="Code, Titel oder Bereich …"
          class="min-w-48 flex-1"
        />
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-refresh-cw"
          class="rounded-full"
          :loading="importsLoading"
          :disabled="!canLoadImports || !effectiveOrgId"
          @click="emit('loadImports')"
        >
          Imports laden
        </UButton>
      </div>
      <UAlert
        v-if="importsError"
        color="warning"
        variant="subtle"
        role="status"
        :description="importsError"
      />
      <ul v-if="imports.length" class="grid max-h-48 gap-1.5 overflow-y-auto">
        <li
          v-for="item in imports"
          :key="item.job_id"
          class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline bg-elevated px-3 py-2 text-xs"
        >
          <div class="min-w-0">
            <p class="font-medium text-default">{{ item.title || item.external_id || item.code }}</p>
            <p class="text-muted tabular-nums">
              {{ item.session_count }} Termin(e) · {{ formatBlockDuration(item.scheduled_minutes) }}
            </p>
          </div>
          <UButton
            type="button"
            color="neutral"
            variant="soft"
            size="xs"
            class="rounded-full"
            @click="emit('inspectImport', item)"
          >
            Prüfen
          </UButton>
        </li>
      </ul>
    </div>
    <USeparator />
    <div class="grid gap-2">
      <FieldLabel label="Paket-JSON importieren (schema_version 2)">
        <UTextarea
          v-model="packageJson"
          :rows="4"
          placeholder='{"schema_version":2,"source_key":"...","source_version":"...","jobs":[...]}'
          class="w-full"
        />
      </FieldLabel>
      <div class="flex flex-wrap gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-eye"
          class="rounded-full"
          :loading="previewLoading"
          :disabled="!canPreview || !effectiveOrgId"
          @click="emit('preview')"
        >
          Vorschau prüfen
        </UButton>
        <UButton
          v-if="previewResult"
          type="button"
          color="primary"
          variant="solid"
          size="sm"
          icon="i-lucide-upload"
          class="rounded-full"
          :loading="commitLoading"
          :disabled="!canCommit || commitLoading"
          @click="emit('commit')"
        >
          Paket importieren
        </UButton>
      </div>
      <UAlert
        v-if="commitNotice"
        color="success"
        variant="subtle"
        role="status"
        :description="commitNotice"
      />
      <UAlert v-if="previewError" color="error" variant="subtle" role="alert" :description="previewError" />
      <div
        v-if="previewResult"
        class="grid gap-1.5 rounded-xl border border-hairline bg-elevated p-3 text-xs"
      >
        <p class="font-medium text-default tabular-nums">
          {{ previewResult.blocks.length }} Baustein(e) geprüft · {{ previewResult.internal_rows }} interne
          Planzeile(n)
        </p>
        <ul class="grid max-h-36 gap-1 overflow-y-auto">
          <li
            v-for="block in previewResult.blocks"
            :key="block.external_id"
            class="flex flex-wrap items-center justify-between gap-2"
          >
            <span class="min-w-0 font-medium text-default">
              {{ block.external_id }}
              <span v-if="block.review_warning" class="font-normal text-warning">
                · {{ blockWarningLabels[block.review_warning] ?? block.review_warning }}
              </span>
            </span>
            <UBadge color="neutral" variant="subtle" size="xs">
              {{ blockDecisionLabels[block.decision] ?? block.decision }}
            </UBadge>
          </li>
        </ul>
      </div>
    </div>
  </div>
</template>
