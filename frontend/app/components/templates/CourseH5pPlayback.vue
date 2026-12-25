<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, ref, watch } from 'vue'
import { useRuntimeConfig } from '#imports'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import H5pActivityList from '~/components/organisms/H5pActivityList.vue'
import { useCourseH5pPlayback } from '~/composables/courses/useCourseH5pPlayback'
import type { WorkspaceContext } from '~/lib/course-workspace'
import { portalCardClass } from '~/lib/tones'

const H5pRuntimeFrame = defineAsyncComponent(() => import('~/components/organisms/H5pRuntimeFrame.vue'))

const props = withDefaults(
  defineProps<{
    ctx?: WorkspaceContext
    runId: string
    allowAssessment?: boolean
    existingOnly?: boolean
    contentHost?: string
  }>(),
  { allowAssessment: true, existingOnly: false },
)

const runtimeConfig = useRuntimeConfig()
const rawHost = computed(() => String(props.contentHost ?? runtimeConfig.public.h5pContentHost ?? ''))

const state = useCourseH5pPlayback({
  ctx: computed(() => props.ctx),
  runId: computed(() => props.runId),
  rawHost,
  allowAssessment: computed(() => props.allowAssessment),
  existingOnly: computed(() => props.existingOnly),
})

const expanded = ref(false)
function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && expanded.value) {
    event.stopPropagation()
    expanded.value = false
  }
}
watch(
  () => state.launch.value,
  (next) => {
    if (!next) expanded.value = false
  },
)
watch(expanded, (isExpanded, _, onCleanup) => {
  if (!isExpanded || typeof window === 'undefined') return
  window.addEventListener('keydown', onKeydown)
  onCleanup(() => window.removeEventListener('keydown', onKeydown))
})
onBeforeUnmount(() => {
  expanded.value = false
})

function openWithdraw(pkg: NonNullable<typeof state.withdrawing.value>) {
  state.error.value = ''
  state.withdrawing.value = pkg
}
function closeWithdraw() {
  if (state.busy.value) return
  state.withdrawing.value = null
  state.error.value = ''
}
</script>

<template>
  <UCard
    v-if="state.visible.value"
    :class="[portalCardClass({ accent: 'lilac' }), 'min-w-0']"
    :ui="{ body: 'grid min-w-0 gap-4 p-4' }"
  >
    <div class="grid gap-1">
      <h3 class="font-display text-base font-semibold text-default">Interaktive H5P-Aktivitäten</h3>
      <UAlert
        v-if="!state.host.value"
        color="info"
        variant="subtle"
        description="Die isolierte H5P-Laufzeitumgebung ist für diese Installation nicht konfiguriert."
      />
    </div>

    <UAlert
      v-if="!state.online.value"
      color="info"
      variant="subtle"
      role="status"
      description="H5P-Aktivitäten sind nur mit aktiver Internetverbindung verfügbar."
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
      message="Die H5P-Aktivitäten konnten nicht geladen werden."
      @retry="state.reload"
    />
    <template v-else-if="state.catalogue.value">
      <PortalDisclosure
        v-if="!existingOnly && state.catalogue.value.can_publish"
        label="H5P-Aktivität veröffentlichen"
      >
        <div class="grid min-w-0 gap-3 text-sm">
          <PortalFilePicker
            label="H5P-Paket (.h5p, max. 10 MiB) auswählen"
            accept=".h5p"
            :disabled="state.reviewing.value || state.busy.value"
            @select="state.selectFile"
          />
          <UAlert
            v-if="state.reviewing.value"
            color="info"
            variant="subtle"
            role="status"
            description="H5P-Paket wird geprüft …"
          />
          <div
            v-if="state.reviewed.value"
            class="grid gap-3 rounded-xl border border-default bg-elevated/30 p-3"
          >
            <p class="whitespace-pre-wrap font-medium text-default">{{ state.reviewed.value.title }}</p>
            <UCheckbox
              v-if="allowAssessment"
              :model-value="state.practice.value"
              :disabled="state.busy.value"
              label="Nur als Übung (ohne Punktbewertung) bereitstellen"
              @update:model-value="state.practice.value = $event === true"
            />
            <div>
              <UButton
                color="primary"
                variant="solid"
                size="sm"
                class="rounded-full"
                :loading="state.busy.value"
                :disabled="!state.host.value || state.busy.value"
                @click="state.publish"
              >
                Veröffentlichen
              </UButton>
            </div>
          </div>
        </div>
      </PortalDisclosure>

      <H5pActivityList
        :packages="state.catalogue.value.packages"
        :host-available="Boolean(state.host.value)"
        :can-publish="state.catalogue.value.can_publish"
        :busy="state.busy.value"
        :loading-launch="state.loadingLaunch.value"
        @open="state.openPackage"
        @withdraw="openWithdraw"
      />

      <AsyncState v-if="state.loadingLaunch.value" state="loading" variant="detail" :count="2" />
      <div
        v-if="state.launch.value"
        :class="
          expanded
            ? 'fixed inset-3 z-50 flex flex-col gap-3 overflow-y-auto rounded-2xl border border-default bg-default p-4 shadow-2xl [&_iframe]:h-[calc(100dvh-10rem)]'
            : 'grid min-w-0 gap-2'
        "
      >
        <div class="flex flex-wrap justify-end gap-2">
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
        </div>
        <H5pRuntimeFrame
          :key="state.launch.value.sessionId"
          :launch="state.launch.value"
          :can-complete="state.catalogue.value.can_complete"
          @progress="state.reportProgress"
          @close="
            () => {
              expanded = false
              state.closeLaunch()
            }
          "
        />
      </div>
    </template>

    <UAlert
      v-if="state.notice.value"
      color="success"
      variant="subtle"
      role="status"
      :description="state.notice.value"
    />
    <UAlert
      v-if="state.loadWarning.value"
      color="warning"
      variant="subtle"
      role="status"
      :description="state.loadWarning.value"
    />
    <UAlert
      v-if="state.error.value && state.error.value !== state.loadWarning.value && !state.withdrawing.value"
      color="error"
      variant="subtle"
      role="alert"
      :description="state.error.value"
    />

    <UModal
      :open="Boolean(state.withdrawing.value)"
      title="H5P-Aktivität zurückziehen"
      :description="state.withdrawing.value?.title"
      :dismissible="!state.busy.value"
      @update:open="!$event && closeWithdraw()"
    >
      <template #body>
        <div class="grid gap-2 text-sm">
          <p class="text-muted">
            Die H5P-Aktivität wird aus dem Kurs entfernt und kann nicht mehr geöffnet werden.
          </p>
          <UAlert
            v-if="state.error.value"
            color="error"
            variant="subtle"
            role="alert"
            :description="state.error.value"
          />
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="state.busy.value"
            @click="closeWithdraw"
          >
            Abbrechen
          </UButton>
          <UButton
            color="error"
            variant="solid"
            class="rounded-full"
            :loading="state.busy.value"
            :disabled="state.busy.value"
            @click="state.confirmWithdraw"
          >
            Zurückziehen bestätigen
          </UButton>
        </div>
      </template>
    </UModal>
  </UCard>
</template>
