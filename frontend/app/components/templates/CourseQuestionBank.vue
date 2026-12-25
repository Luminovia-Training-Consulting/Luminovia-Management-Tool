<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import H5pAttributionCard from '~/components/organisms/H5pAttributionCard.vue'
import { useCourseQuestionBank } from '~/composables/courses/useCourseQuestionBank'
import {
  difficultyLabels,
  questionDifficulties,
  type BankQuestion,
  type QuestionDifficulty,
} from '~/lib/question-bank'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import type { TemplateContext } from '~/lib/template-library'

const H5pQuestionImportPanel = defineAsyncComponent(
  () => import('~/components/organisms/H5pQuestionImportPanel.vue'),
)

const props = withDefaults(
  defineProps<{
    ctx?: TemplateContext
    courseId: string
    selected: ReadonlySet<string>
    canSelect: boolean
    allowPackageImport?: boolean
  }>(),
  { allowPackageImport: false },
)

const emit = defineEmits<{
  select: [question: BankQuestion]
}>()

const open = ref(false)
const state = useCourseQuestionBank({
  ctx: computed(() => props.ctx),
  runId: computed(() => props.courseId),
  open: computed(() => open.value),
})

const difficultyItems: PortalSelectItem[] = questionDifficulties.map((value) =>
  selectItem(difficultyLabels[value], value),
)

const optionItems = computed<PortalSelectItem[]>(() =>
  (state.draft.value?.content.options ?? []).map((option, position) =>
    selectItem(`${position + 1}. ${option || 'Option'}`, String(position)),
  ),
)

function updateOptions(text: string) {
  const draft = state.draft.value
  if (!draft) return
  const options = text.split('\n')
  draft.content.options = options
  draft.content.correct = Math.min(draft.content.correct, Math.max(0, options.length - 1))
}

function updateDifficulty(raw: unknown) {
  const draft = state.draft.value
  if (!draft) return
  const value = fromSelectValue(raw)
  const match = questionDifficulties.find((entry) => entry === value)
  if (match) draft.difficulty = match as QuestionDifficulty
}
</script>

<template>
  <PortalDisclosure v-model:open="open" label="Fragenbank & H5P-Import">
    <template #icon>
      <UIcon name="i-lucide-database" class="size-4 text-primary" aria-hidden="true" />
    </template>
    <div class="grid min-w-0 gap-3 text-sm">
      <UAlert
        v-if="!state.online.value"
        color="info"
        variant="subtle"
        role="status"
        description="Die Fragenbank ist nur mit aktiver Internetverbindung verfügbar."
      />
      <template v-else>
        <div class="flex flex-wrap items-end justify-between gap-2">
          <SearchField
            :model-value="state.search.value"
            label="Fragenbank durchsuchen"
            placeholder="Thema oder Fragetext"
            class="min-w-0 flex-1"
            @update:model-value="state.setSearch($event)"
          />
          <UButton
            color="neutral"
            variant="soft"
            size="sm"
            icon="i-lucide-plus"
            class="rounded-full"
            :disabled="state.saving.value"
            @click="state.startEdit()"
          >
            Neue Frage
          </UButton>
        </div>

        <UCheckbox
          :model-value="state.archived.value"
          label="Archivierte Fragen anzeigen"
          @update:model-value="state.setArchived($event === true)"
        />

        <H5pQuestionImportPanel
          v-if="allowPackageImport"
          :course-id="courseId"
          :selected-ids="selected"
          :can-select="canSelect"
          :parse-busy="state.parseBusy.value"
          :parse-error-reason="state.parseErrorReason.value"
          :preview="state.importPreview.value"
          :import-busy="state.importBusy.value"
          :import-save-error="state.importSaveError.value"
          :imported-questions="state.importedQuestions.value"
          @file-select="state.parseH5pFile"
          @save="state.saveImportedPackage"
          @select="emit('select', $event)"
        />

        <form
          v-if="state.draft.value"
          class="grid gap-3 rounded-xl border border-default bg-elevated/30 p-3"
          @submit.prevent="state.submitDraft"
        >
          <fieldset :disabled="state.saving.value || state.conflict.value" class="grid gap-3">
            <h4 class="font-medium text-default">
              {{ state.draft.value.revision ? 'Frage bearbeiten' : 'Neue Frage anlegen' }}
            </h4>
            <UFormField label="Thema" required>
              <UInput v-model="state.draft.value.topic" required maxlength="120" class="w-full" />
            </UFormField>
            <UFormField label="Schwierigkeitsgrad">
              <USelect
                :model-value="state.draft.value.difficulty"
                :items="difficultyItems"
                value-key="value"
                label-key="label"
                class="w-full"
                @update:model-value="updateDifficulty"
              />
            </UFormField>
            <UFormField label="Fragetext" required>
              <UInput v-model="state.draft.value.content.prompt" required maxlength="500" class="w-full" />
            </UFormField>
            <UFormField label="Antwortoptionen (eine pro Zeile, 2–6)" required>
              <UTextarea
                :model-value="state.draft.value.content.options.join('\n')"
                :rows="4"
                maxlength="1805"
                required
                class="w-full"
                @update:model-value="updateOptions(String($event ?? ''))"
              />
            </UFormField>
            <UFormField label="Richtige Antwort">
              <USelect
                :model-value="String(state.draft.value.content.correct)"
                :items="optionItems"
                value-key="value"
                label-key="label"
                class="w-full"
                @update:model-value="state.draft.value.content.correct = Number(fromSelectValue($event) || 0)"
              />
            </UFormField>
          </fieldset>
          <div class="flex flex-wrap gap-2">
            <UButton
              type="submit"
              color="primary"
              variant="solid"
              size="sm"
              class="rounded-full"
              :loading="state.saving.value"
              :disabled="state.saving.value || state.conflict.value"
            >
              Frage speichern
            </UButton>
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full"
              :disabled="state.saving.value"
              @click="state.cancelEdit"
            >
              Abbrechen
            </UButton>
          </div>
        </form>

        <UAlert
          v-if="state.invalid.value && state.draft.value"
          color="warning"
          variant="subtle"
          role="alert"
          description="Bitte Thema, Fragetext, 2–6 gültige Antwortoptionen und die richtige Antwort prüfen."
        />
        <UAlert
          v-if="state.saveError.value"
          color="error"
          variant="subtle"
          role="alert"
          :description="
            state.conflict.value
              ? 'Diese Frage wurde zwischenzeitlich geändert. Bitte neu laden.'
              : 'Die Frage konnte nicht gespeichert werden.'
          "
        />
        <UButton
          v-if="state.conflict.value"
          color="neutral"
          variant="soft"
          size="sm"
          class="justify-self-start rounded-full"
          @click="
            () => {
              state.cancelEdit()
              state.reload()
            }
          "
        >
          Fragenbank neu laden
        </UButton>
        <UAlert
          v-if="state.savedNotice.value"
          color="success"
          variant="subtle"
          role="status"
          description="Fragenbank gespeichert."
        />

        <AsyncState
          v-if="state.loading.value && !state.list.value"
          state="loading"
          variant="rows"
          :count="2"
        />
        <AsyncState
          v-else-if="state.loadError.value"
          state="unavailable"
          message="Die Fragenbank konnte nicht geladen werden."
          @retry="state.reload"
        />
        <template v-else-if="state.list.value">
          <p v-if="!state.list.value.items.length" class="text-muted">Keine passenden Fragen gefunden.</p>
          <ul v-else class="grid gap-3">
            <li
              v-for="question in state.list.value.items"
              :key="question.id"
              :class="[
                'grid gap-2 rounded-xl border p-3',
                selected.has(question.id) ? 'border-success/40 bg-success/5' : 'border-default',
              ]"
            >
              <strong class="break-words text-default">{{ question.content.prompt }}</strong>
              <H5pAttributionCard v-if="question.h5p_attribution" :credits="question.h5p_attribution" />
              <p class="text-xs text-muted">
                {{ question.topic }} · {{ difficultyLabels[question.difficulty] }} · Rev.
                {{ question.revision }}
              </p>
              <div v-if="selected.has(question.id) || question.archived" class="flex flex-wrap gap-1.5">
                <UBadge
                  v-if="selected.has(question.id)"
                  color="success"
                  variant="subtle"
                  size="sm"
                  class="w-fit"
                >
                  <UIcon name="i-lucide-check" class="me-1 size-3" aria-hidden="true" />
                  Im Wissenscheck
                </UBadge>
                <UBadge v-if="question.archived" color="neutral" variant="outline" size="sm" class="w-fit">
                  Archiviert
                </UBadge>
              </div>
              <div class="flex flex-wrap gap-2">
                <UButton
                  v-if="!question.archived"
                  color="primary"
                  variant="soft"
                  size="sm"
                  class="rounded-full"
                  :disabled="!canSelect || selected.has(question.id)"
                  @click="emit('select', question)"
                >
                  {{ selected.has(question.id) ? 'Bereits übernommen' : 'In Wissenscheck übernehmen' }}
                </UButton>
                <UButton
                  v-if="question.can_edit && !question.archived"
                  color="neutral"
                  variant="ghost"
                  size="sm"
                  class="rounded-full"
                  :disabled="state.saving.value"
                  @click="state.startEdit(question)"
                >
                  Bearbeiten
                </UButton>
                <UButton
                  v-if="question.can_edit"
                  color="neutral"
                  variant="ghost"
                  size="sm"
                  class="rounded-full"
                  :disabled="state.saving.value"
                  @click="state.toggleArchived(question)"
                >
                  {{ question.archived ? 'Wiederherstellen' : 'Archivieren' }}
                </UButton>
              </div>
            </li>
          </ul>
          <div v-if="state.offset.value > 0 || state.list.value.has_more" class="flex flex-wrap gap-2">
            <UButton
              v-if="state.offset.value > 0"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              @click="state.prevPage"
            >
              Zurück
            </UButton>
            <UButton
              v-if="state.list.value.has_more"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              @click="state.nextPage"
            >
              Weiter
            </UButton>
          </div>
        </template>
      </template>
    </div>
  </PortalDisclosure>
</template>
