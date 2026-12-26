<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, ref, watch } from 'vue'
import { useRuntimeConfig } from '#imports'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ScormPackageReviewForm from '~/components/organisms/ScormPackageReviewForm.vue'
import ScormStaticPlayer from '~/components/organisms/ScormStaticPlayer.vue'
import { useCourseScormMaterials } from '~/composables/courses/useCourseScormMaterials'
import type { WorkspaceContext } from '~/lib/course-workspace'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const ScormActiveFrame = defineAsyncComponent(() => import('~/components/organisms/ScormActiveFrame.vue'))

const props = withDefaults(
  defineProps<{
    ctx?: WorkspaceContext
    runId: string
    editable?: boolean
    allowRuntime?: boolean
    existingOnly?: boolean
  }>(),
  { editable: false, allowRuntime: true, existingOnly: false },
)

const runtimeConfig = useRuntimeConfig()
const scormConfig = computed(() => ({
  domain: String(runtimeConfig.public.scormRuntimeDomain ?? ''),
  testOrigin: String(runtimeConfig.public.scormRuntimeTestOrigin ?? ''),
  isDev: import.meta.dev,
}))

const state = useCourseScormMaterials({
  ctx: computed(() => props.ctx),
  runId: computed(() => props.runId),
  runtimeConfig: scormConfig,
  editable: computed(() => props.editable),
  allowRuntime: computed(() => props.allowRuntime),
  existingOnly: computed(() => props.existingOnly),
})

const packageItems = computed<PortalSelectItem[]>(() => [
  selectItem('SCORM-Paket wählen', ''),
  ...(state.catalogue.value?.packages ?? []).map((pkg) => selectItem(pkg.title, pkg.id)),
])

const expanded = ref(false)
function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && expanded.value) {
    event.stopPropagation()
    expanded.value = false
  }
}
watch(
  () => state.activePackage.value,
  (next) => {
    if (!next) expanded.value = false
  },
)
watch(expanded, (isExpanded, _, onCleanup) => {
  if (!isExpanded || typeof window === 'undefined') return
  window.addEventListener('keydown', onKeydown)
  onCleanup(() => window.removeEventListener('keydown', onKeydown))
})
function closeActivePackage() {
  if (state.runtimeSaving.value) return
  expanded.value = false
  state.selectPackage('')
}
onBeforeUnmount(() => {
  expanded.value = false
  state.openedId.value = ''
})
</script>

<template>
  <UCard
    v-if="state.visible.value"
    :class="[portalCardClass({ accent: 'blue' }), 'min-w-0']"
    :ui="{ body: 'grid min-w-0 gap-4 p-4' }"
  >
    <h3 class="font-display text-base font-semibold text-default">SCORM-1.2-Lernpakete</h3>

    <ScormPackageReviewForm
      v-if="editable && !existingOnly"
      :has-file="Boolean(state.chosen.value)"
      :review-busy="state.reviewBusy.value"
      :review-error="state.reviewError.value"
      :report="state.reviewReport.value"
      :runtime-available="state.runtimeAvailable.value"
      :use-runtime="state.useRuntime.value"
      :publish-busy="state.publishBusy.value"
      :publish-error="state.publishError.value"
      :publish-notice="state.publishNotice.value"
      :online="state.online.value"
      @file-select="state.handleFileChange"
      @inspect="state.inspectPackage"
      @cancel="state.cancelReview"
      @update:use-runtime="state.useRuntime.value = $event"
      @publish="state.publishPackage"
    />

    <UAlert
      v-if="state.loadWarning.value"
      color="warning"
      variant="subtle"
      role="status"
      :description="state.loadWarning.value"
    >
      <template #actions>
        <UButton
          color="neutral"
          variant="outline"
          size="xs"
          class="rounded-full"
          :disabled="state.runtimeSaving.value"
          @click="state.reload"
        >
          Erneut versuchen
        </UButton>
      </template>
    </UAlert>

    <UAlert
      v-if="!state.online.value"
      color="info"
      variant="subtle"
      role="status"
      description="SCORM-Pakete sind nur mit aktiver Internetverbindung verfügbar."
    />
    <AsyncState
      v-else-if="state.loading.value && !state.catalogue.value"
      state="loading"
      variant="rows"
      :count="2"
    />
    <AsyncState
      v-else-if="state.loadError.value"
      state="unavailable"
      message="Die SCORM-Pakete konnten nicht geladen werden."
      @retry="state.reload"
    />
    <p v-else-if="!state.catalogue.value?.packages.length" class="text-sm text-muted">
      Keine SCORM-Pakete veröffentlicht.
    </p>
    <template v-else-if="state.catalogue.value">
      <UFormField label="SCORM-Paket auswählen">
        <USelect
          :model-value="toSelectValue(state.selectedId.value)"
          :items="packageItems"
          value-key="value"
          label-key="label"
          :disabled="state.runtimeSaving.value"
          class="w-full"
          @update:model-value="state.selectPackage(fromSelectValue($event))"
        />
      </UFormField>

      <div v-if="state.chosenPackage.value" class="grid gap-3">
        <p role="status" class="text-sm text-muted tabular-nums">
          Fortschritt: {{ state.chosenPackage.value.completed.length }} von
          {{ state.chosenPackage.value.lessons.length }} Lektionen abgeschlossen
        </p>
        <div class="flex flex-wrap gap-2">
          <UButton
            v-if="state.openedId.value !== state.chosenPackage.value.id"
            color="primary"
            variant="soft"
            size="sm"
            icon="i-lucide-play"
            class="rounded-full"
            @click="state.openSelectedPackage"
          >
            Paket öffnen
          </UButton>
          <UButton
            v-else
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-x"
            class="rounded-full"
            :disabled="state.runtimeSaving.value"
            @click="closeActivePackage"
          >
            Schließen
          </UButton>
          <UButton
            v-if="state.catalogue.value.can_publish"
            color="neutral"
            variant="ghost"
            size="sm"
            icon="i-lucide-eye-off"
            class="rounded-full"
            :disabled="state.runtimeSaving.value"
            @click="
              () => {
                state.withdrawError.value = ''
                state.withdrawing.value = state.chosenPackage.value ?? null
              }
            "
          >
            Zurückziehen
          </UButton>
        </div>
      </div>

      <div
        v-if="state.activePackage.value"
        :class="
          expanded
            ? 'fixed inset-3 z-50 flex flex-col gap-3 overflow-y-auto rounded-2xl border border-default bg-default p-4 shadow-2xl [&_iframe]:h-[calc(100dvh-13rem)]'
            : 'grid min-w-0 gap-3'
        "
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <p class="truncate font-medium text-default">{{ state.activePackage.value.title }}</p>
          <div class="flex flex-wrap gap-2">
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              :icon="expanded ? 'i-lucide-minimize-2' : 'i-lucide-maximize-2'"
              class="rounded-full"
              :aria-pressed="expanded"
              @click="expanded = !expanded"
            >
              {{ expanded ? 'Normale Ansicht' : 'Große Lektionsansicht' }}
            </UButton>
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-x"
              class="rounded-full"
              :disabled="state.runtimeSaving.value"
              @click="closeActivePackage"
            >
              Schließen
            </UButton>
          </div>
        </div>
        <UAlert
          v-if="
            state.activePackage.value.playback === 'runtime' &&
            (state.runtimeArchiveError.value ||
              (state.runtimeError.value && state.runtimeState.value === null))
          "
          color="warning"
          variant="subtle"
          role="alert"
          description="Die SCORM-Laufzeitdaten konnten nicht vollständig geladen werden."
        >
          <template #actions>
            <UButton
              color="neutral"
              variant="outline"
              size="xs"
              class="rounded-full"
              :disabled="state.runtimeSaving.value"
              @click="state.retryRuntimeArchive"
            >
              Lektion erneut laden
            </UButton>
          </template>
        </UAlert>
        <UAlert
          v-if="state.activePackage.value.playback === 'runtime' && state.runtimeSaveError.value"
          color="error"
          variant="subtle"
          role="alert"
          description="Der SCORM-Fortschritt konnte nicht gespeichert werden."
        >
          <template #actions>
            <UButton
              color="neutral"
              variant="outline"
              size="xs"
              class="rounded-full"
              :disabled="state.runtimeSaving.value"
              @click="state.retryRuntimeCommit"
            >
              Speichern wiederholen
            </UButton>
          </template>
        </UAlert>
        <ScormActiveFrame
          v-if="state.activePackage.value.playback === 'runtime'"
          :key="state.activePackage.value.id"
          :summary="state.activePackage.value"
          :archive="state.runtimeArchive.value"
          :archive-error="state.runtimeArchiveError.value"
          :lesson-id="state.runtimeLessonId.value"
          :launch-id="state.runtimeLaunchId.value"
          :runtime-url="state.runtimeUrl.value"
          :runtime-state="state.runtimeState.value"
          :runtime-error="state.runtimeError.value"
          :saving="state.runtimeSaving.value"
          :saved="state.runtimeSaved.value"
          :scorm-version="state.activePackage.value.scorm_version ?? '1.2'"
          :cmi5="state.activePackage.value.cmi5"
          @select-lesson="
            (lessonId) =>
              state.activePackage.value && state.selectRuntimeLesson(state.activePackage.value, lessonId)
          "
          @commit="state.commitRuntime"
          @commit2004="state.commitRuntime2004"
          @frame-error="state.runtimeError.value = true"
        />
        <ScormStaticPlayer
          v-else
          :key="state.activePackage.value.id"
          :summary="state.activePackage.value"
          :archive="state.staticArchive.value"
          :lesson-id="state.staticLessonId.value"
          :loading="state.staticLoading.value"
          :error="state.staticError.value"
          :can-complete="state.catalogue.value.can_complete"
          :complete-busy="state.staticCompleteBusy.value"
          :complete-error="state.staticCompleteError.value"
          @update:lesson-id="state.staticLessonId.value = $event"
          @complete="state.completeStaticLesson"
        />
      </div>
    </template>

    <UModal
      :open="Boolean(state.withdrawing.value)"
      title="SCORM-Paket zurückziehen"
      :description="state.withdrawing.value?.title"
      :dismissible="!state.withdrawBusy.value"
      @update:open="!$event && !state.withdrawBusy.value && (state.withdrawing.value = null)"
    >
      <template #body>
        <div class="grid gap-2 text-sm">
          <p class="text-muted">Das SCORM-Paket wird für diesen Kurs zurückgezogen.</p>
          <UAlert
            v-if="state.withdrawError.value"
            color="error"
            variant="subtle"
            role="alert"
            :description="state.withdrawError.value"
          />
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="state.withdrawBusy.value"
            @click="state.withdrawing.value = null"
          >
            Abbrechen
          </UButton>
          <UButton
            color="error"
            variant="solid"
            class="rounded-full"
            :loading="state.withdrawBusy.value"
            :disabled="!state.online.value || state.withdrawBusy.value"
            @click="state.confirmWithdraw"
          >
            Zurückziehen bestätigen
          </UButton>
        </div>
      </template>
    </UModal>
  </UCard>
</template>
