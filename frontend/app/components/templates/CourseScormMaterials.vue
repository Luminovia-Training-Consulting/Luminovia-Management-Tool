<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import { useRuntimeConfig } from '#app'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ScormPackageReviewForm from '~/components/organisms/ScormPackageReviewForm.vue'
import ScormStaticPlayer from '~/components/organisms/ScormStaticPlayer.vue'
import { useCourseScormMaterials } from '~/composables/courses/useCourseScormMaterials'
import type { WorkspaceContext } from '~/lib/course-workspace'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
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
          :model-value="state.selectedId.value"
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

      <template v-if="state.activePackage.value">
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
          @select-lesson="
            (lessonId) =>
              state.activePackage.value && state.selectRuntimeLesson(state.activePackage.value, lessonId)
          "
          @commit="state.commitRuntime"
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
      </template>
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
