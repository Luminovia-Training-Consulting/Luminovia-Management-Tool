<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import LearningAssessmentCharts from '~/components/organisms/LearningAssessmentCharts.vue'
import { useLearningAnalytics } from '~/composables/analytics/useLearningAnalytics'
import { useLocale } from '~/composables/useLocale'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  learningPresetItems,
  learningReportStatus,
  learningScopeLabels,
  learningStatusLabels,
  type AnalyticsScope,
} from '~/lib/learning-analytics'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{ fixedScope?: AnalyticsScope }>()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const { locale, word } = useLocale()
let workspaceController = new AbortController()
onScopeDispose(() => workspaceController.abort())

const analytics = useLearningAnalytics({
  getContext: () =>
    client && session.value
      ? { client, session: session.value, permissions: permissions.value, signal: workspaceController.signal }
      : null,
  getActorKey: () =>
    client && session.value ? `${session.value.user.id}:${permissions.value.join(',')}` : '',
  fixedScope: props.fixedScope,
  locale,
})

const fromDraft = ref('')
const throughDraft = ref('')
watch(
  () => [analytics.activePeriod.value.from, analytics.activePeriod.value.through],
  ([from, through]) => {
    fromDraft.value = from ?? ''
    throughDraft.value = through ?? ''
  },
  { immediate: true },
)

const scopeLabels = computed(() => learningScopeLabels(locale.value))
const scopeItems = computed(() =>
  analytics.scopes.value.map((value) => ({ value, label: scopeLabels.value[value] })),
)
const orgItems = computed(() => [
  ...(analytics.scope.value === 'staff'
    ? [{ value: '__all__', label: word('Alle zugänglichen Unternehmen', 'All accessible companies') }]
    : []),
  ...analytics.organisations.value.map((org) => ({ value: org.id, label: org.name })),
])
const presetItems = computed(() => learningPresetItems(locale.value, Boolean(analytics.customPeriod.value)))
const statusItems = computed(() => {
  const labels = learningStatusLabels(locale.value)
  return learningReportStatus.options.map((value) => ({ value, label: labels[value] }))
})
const reportScopeLabel = computed(() =>
  analytics.scope.value === 'personal'
    ? scopeLabels.value.personal
    : (analytics.selectedOrganisation.value?.name ??
      word('Alle zugänglichen Unternehmen', 'All accessible companies')),
)
const offlineText = computed(() =>
  word(
    'Stelle eine Verbindung her, um die aktuellen Kurszahlen zu laden.',
    'Connect to load current course figures.',
  ),
)
const unavailableText = computed(() =>
  word(
    'Für deine Rolle sind derzeit keine LMS-Analysen verfügbar.',
    'LMS analytics are currently unavailable for your role.',
  ),
)

function onOrgChange(next: unknown) {
  const value = String(next ?? '')
  analytics.setOrganisation(value === '__all__' ? '' : value)
}
watch(
  () => session.value?.user.id,
  () => {
    workspaceController.abort()
    workspaceController = new AbortController()
  },
)
</script>

<template>
  <div class="grid min-w-0 gap-6">
    <PageHeader
      accent="blue"
      :level="1"
      :eyebrow="word('Lernbereich', 'Learning')"
      :title="word('LMS-Analysen', 'LMS analytics')"
      :description="
        word(
          'Teilnahme, Anwesenheit, Bewertungen und Abschlüsse nach Kurs und Zeitraum.',
          'Participation, attendance, assessments and completion by course and period.',
        )
      "
    >
      <template #actions>
        <UButton
          to="/learning"
          color="neutral"
          variant="outline"
          icon="i-lucide-arrow-left"
          class="rounded-full"
        >
          {{ word('Zurück zu Kursen', 'Back to courses') }}
        </UButton>
      </template>
    </PageHeader>

    <UAlert
      v-if="analytics.accessState.value === 'offline'"
      color="warning"
      variant="soft"
      role="status"
      :title="offlineText"
    />
    <AsyncState v-else-if="analytics.accessState.value === 'loading'" state="loading" />
    <AsyncState
      v-else-if="analytics.accessState.value === 'error'"
      state="unavailable"
      @retry="analytics.retryAccess()"
    />
    <UAlert
      v-else-if="analytics.accessState.value === 'unavailable' || !analytics.hasAccess.value"
      color="neutral"
      variant="soft"
      :title="unavailableText"
    />
    <UAlert
      v-else-if="!analytics.scope.value"
      color="warning"
      variant="soft"
      :title="
        analytics.companyScopeAmbiguous.value
          ? word(
              'Deinem Konto sind mehrere Unternehmen zugeordnet. Die Unternehmensauswertung erfordert eine eindeutige Zuordnung.',
              'Your account belongs to several companies. Company analytics requires a single confirmed company.',
            )
          : unavailableText
      "
    />
    <template v-else>
      <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid gap-4 p-4 sm:p-5' }">
        <div class="flex flex-wrap items-center justify-between gap-2 text-sm">
          <p class="text-muted">
            <strong class="font-semibold text-default">{{ reportScopeLabel }}</strong>
            · {{ analytics.activePeriod.value.from }} – {{ analytics.activePeriod.value.through }}
            <template v-if="analytics.search.value"> · „{{ analytics.search.value }}“</template>
          </p>
          <UButton
            v-if="analytics.activeFilterCount.value > 0"
            color="neutral"
            variant="ghost"
            size="sm"
            class="rounded-full"
            @click="analytics.resetFilters()"
          >
            {{ word('Filter zurücksetzen', 'Reset filters') }}
          </UButton>
        </div>

        <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <UFormField v-if="scopeItems.length > 1" :label="word('Auswertung für', 'Report scope')">
            <USelect
              :model-value="analytics.scope.value"
              :items="scopeItems"
              value-key="value"
              label-key="label"
              :aria-label="word('Auswertung für', 'Report scope')"
              class="w-full"
              @update:model-value="analytics.setScope(String($event ?? ''))"
            />
          </UFormField>
          <UFormField
            v-if="
              analytics.access.value?.staff &&
              analytics.scope.value !== 'personal' &&
              analytics.organisations.value.length
            "
            :label="word('Unternehmen', 'Company')"
          >
            <USelect
              :model-value="analytics.selectedOrganisation.value?.id || '__all__'"
              :items="orgItems"
              value-key="value"
              label-key="label"
              :aria-label="word('Unternehmen auswählen', 'Select company')"
              class="w-full"
              @update:model-value="onOrgChange"
            />
          </UFormField>
          <UFormField :label="word('Zeitraum', 'Date range')">
            <USelect
              :model-value="analytics.customPeriod.value ? 'custom' : analytics.preset.value"
              :items="presetItems"
              value-key="value"
              label-key="label"
              :aria-label="word('Zeitraum', 'Date range')"
              class="w-full"
              @update:model-value="analytics.setPreset(String($event ?? ''))"
            />
          </UFormField>
          <UFormField :label="word('Kursstatus', 'Course status')">
            <USelect
              :model-value="analytics.status.value"
              :items="statusItems"
              value-key="value"
              label-key="label"
              :aria-label="word('Kursstatus', 'Course status')"
              class="w-full"
              @update:model-value="analytics.setStatus(String($event ?? 'all'))"
            />
          </UFormField>
        </div>

        <div class="grid gap-3 lg:grid-cols-2">
          <form
            class="flex flex-wrap items-end gap-2"
            @submit.prevent="analytics.applyCustomPeriod(fromDraft, throughDraft)"
          >
            <UFormField :label="word('Von', 'From')" class="min-w-36 flex-1"
              ><UInput v-model="fromDraft" type="date" class="w-full"
            /></UFormField>
            <UFormField :label="word('Bis', 'Through')" class="min-w-36 flex-1"
              ><UInput v-model="throughDraft" type="date" class="w-full"
            /></UFormField>
            <UButton type="submit" color="neutral" variant="outline" class="rounded-full">{{
              word('Zeitraum anwenden', 'Apply range')
            }}</UButton>
          </form>
          <form class="flex flex-wrap items-end gap-2" @submit.prevent="analytics.applySearch()">
            <UFormField
              :label="word('Kurs oder Klasse suchen', 'Search course or class')"
              class="min-w-44 flex-1"
            >
              <UInput
                v-model="analytics.searchDraft.value"
                type="search"
                maxlength="120"
                icon="i-lucide-search"
                :placeholder="word('Kurs oder Klasse', 'Course or class')"
                class="w-full"
              />
            </UFormField>
            <UButton type="submit" color="primary" variant="solid" class="rounded-full">{{
              word('Suchen', 'Search')
            }}</UButton>
          </form>
        </div>

        <UAlert
          v-if="analytics.dateError.value"
          color="warning"
          variant="soft"
          role="alert"
          :title="
            word(
              'Bitte einen gültigen Zeitraum mit höchstens 731 Tagen auswählen.',
              'Please select a valid date range of at most 731 days.',
            )
          "
        />
        <p class="text-xs text-muted">
          {{
            word(
              `Zeitzone: ${analytics.zone.value} · Der Zeitraum bezieht sich auf den ersten Kurstermin (ohne Termin gilt das Erstelldatum).`,
              `Time zone: ${analytics.zone.value} · The date range uses the first course session (or creation date if none).`,
            )
          }}
        </p>
      </UCard>

      <UAlert
        v-if="analytics.reportState.value === 'offline'"
        color="warning"
        variant="soft"
        role="status"
        :title="offlineText"
      />
      <AsyncState v-else-if="analytics.reportState.value === 'loading'" state="loading" />
      <AsyncState
        v-else-if="analytics.reportState.value === 'error' || analytics.reportState.value === 'unavailable'"
        state="unavailable"
        @retry="analytics.retryReport()"
      />
      <LearningAssessmentCharts
        v-else-if="analytics.report.value"
        :report="analytics.report.value"
        :scope="analytics.scope.value"
        :page="analytics.page.value"
        :locale="locale"
        :exporting="analytics.exporting.value"
        :export-error="analytics.exportError.value"
        @update:page="analytics.setPage($event)"
        @export-csv="analytics.exportCsv()"
        @export-json="analytics.exportJson()"
      />
    </template>
  </div>
</template>
