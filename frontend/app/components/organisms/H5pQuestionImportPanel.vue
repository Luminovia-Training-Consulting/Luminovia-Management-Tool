<script setup lang="ts">
import { computed } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import H5pAttributionCard from '~/components/organisms/H5pAttributionCard.vue'
import { saveBlob } from '~/lib/document-download'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import type { H5pImport } from '~/lib/h5p-import-schema'
import type { BankQuestion } from '~/lib/question-bank'

const props = defineProps<{
  courseId: string
  selectedIds: ReadonlySet<string>
  canSelect: boolean
  parseBusy: boolean
  parseErrorReason: 'archive' | 'question' | 'license' | ''
  preview: H5pImport | null
  importBusy: boolean
  importSaveError: boolean
  importedQuestions: BankQuestion[] | null
}>()

const emit = defineEmits<{
  fileSelect: [file: File]
  save: []
  select: [question: BankQuestion]
}>()

const isCollection = computed(() => Boolean(props.preview && 'questions' in props.preview))

const previewItems = computed(() => {
  if (!props.preview) return []
  return 'questions' in props.preview
    ? props.preview.questions
    : [{ question: props.preview.question, subcontent: null }]
})

const diagnosticIssue = computed<ExchangeDiagnostic | null>(() => {
  if (!props.parseErrorReason) return null
  if (props.parseErrorReason === 'question') {
    return {
      code: 'H5P01',
      message:
        'Das H5P-Paket enthält nicht unterstützte Fragetypen, Medien oder mehrdeutige Antwortoptionen.',
    }
  }
  if (props.parseErrorReason === 'license') {
    return {
      code: 'H5P02',
      message: 'Lizenz- oder Urheberangaben fehlen oder entsprechen nicht CC0 1.0 / CC BY 4.0.',
    }
  }
  return {
    code: 'H5P03',
    message: 'Das H5P-Archiv konnte nicht sicher gelesen werden.',
  }
})

function exportPreviewJson() {
  if (!props.preview) return
  saveBlob(
    new Blob([JSON.stringify(props.preview, null, 2) + '\n'], { type: 'application/json' }),
    `h5p-questions-${props.courseId}.json`,
  )
}
</script>

<template>
  <PortalDisclosure label="Fragen aus H5P-Datei importieren">
    <template #icon>
      <UIcon name="i-lucide-file-up" class="size-4 text-primary" aria-hidden="true" />
    </template>
    <div class="grid min-w-0 gap-3 text-sm">
      <p class="text-muted">
        Unterstützt textbasierte H5P-Pakete (MultiChoice 1.16, TrueFalse 1.8, SingleChoiceSet 1.11,
        QuestionSet 1.20/1.21) unter CC0 1.0 oder CC BY 4.0.
      </p>
      <PortalFilePicker
        label="H5P-Paket (.h5p) auswählen"
        accept=".h5p"
        :disabled="parseBusy || importBusy"
        @select="emit('fileSelect', $event)"
      />
      <UAlert
        v-if="parseBusy"
        color="info"
        variant="subtle"
        role="status"
        description="H5P-Paket wird geprüft …"
      />
      <TransferDiagnostic v-if="diagnosticIssue" :issue="diagnosticIssue" />
      <div v-if="preview" class="flex flex-wrap gap-2">
        <ExportButton format="json" :disabled="importBusy" @click="exportPreviewJson">
          Vorschau als JSON
        </ExportButton>
      </div>
      <div v-if="preview && !importedQuestions" class="grid gap-3">
        <p v-if="isCollection" class="text-xs text-muted">
          Alle Fragen der Sammlung werden als einzelne Fragen in die Fragenbank übernommen.
        </p>
        <ol class="list-decimal space-y-3 ps-5">
          <li v-for="(item, itemIndex) in previewItems" :key="itemIndex" class="space-y-1.5">
            <p class="whitespace-pre-wrap font-medium text-default">{{ item.question.prompt }}</p>
            <ol class="list-decimal ps-5 text-muted">
              <li v-for="(option, optIndex) in item.question.options" :key="option">
                <strong v-if="optIndex === item.question.correct" class="text-default">{{ option }}</strong>
                <span v-else>{{ option }}</span>
              </li>
            </ol>
            <p class="text-xs text-muted">
              Richtige Antwort: {{ item.question.options[item.question.correct] }}
            </p>
            <H5pAttributionCard v-if="item.subcontent" :credits="item.subcontent" question-source />
          </li>
        </ol>
        <H5pAttributionCard :credits="preview.attribution" />
        <div>
          <UButton
            color="primary"
            variant="solid"
            size="sm"
            class="rounded-full"
            :loading="importBusy"
            :disabled="importBusy"
            @click="emit('save')"
          >
            {{ isCollection ? 'Alle Fragen importieren' : 'Frage importieren' }}
          </UButton>
        </div>
      </div>
      <UAlert
        v-if="importSaveError"
        color="error"
        variant="subtle"
        role="alert"
        description="Der Import in die Fragenbank konnte nicht gespeichert werden."
      />
      <div v-if="importedQuestions" class="grid gap-2">
        <UAlert
          color="success"
          variant="subtle"
          role="status"
          :description="
            isCollection
              ? `${importedQuestions.length} Fragen wurden importiert.`
              : importedQuestions[0]?.archived
                ? 'Die Frage war bereits archiviert in der Fragenbank vorhanden.'
                : 'Die Frage wurde in die Fragenbank importiert.'
          "
        />
        <ul class="space-y-2">
          <li
            v-for="question in importedQuestions"
            :key="question.id"
            class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-default p-2.5"
          >
            <span class="min-w-0 flex-1 break-words text-default">{{ question.content.prompt }}</span>
            <UBadge v-if="question.archived" color="neutral" variant="outline" size="sm">Archiviert</UBadge>
            <UButton
              v-else
              color="neutral"
              variant="soft"
              size="sm"
              class="rounded-full"
              :disabled="!canSelect || selectedIds.has(question.id)"
              @click="emit('select', question)"
            >
              In Wissenscheck übernehmen
            </UButton>
          </li>
        </ul>
      </div>
    </div>
  </PortalDisclosure>
</template>
