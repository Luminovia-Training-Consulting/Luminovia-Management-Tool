<script setup lang="ts">
import { useToast } from '#imports'
import { defineAsyncComponent } from 'vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ControlCenterFinanceSection from '~/components/organisms/ControlCenterFinanceSection.vue'
import ControlCenterOperationsSection from '~/components/organisms/ControlCenterOperationsSection.vue'
import { CONTROL_PERIOD_PRESETS, useControlCenter } from '~/composables/admin/useControlCenter'
import type { AdminContext } from '~/lib/admin'
import { validPeriod } from '~/lib/control'
import { invoiceDate } from '~/lib/finance'

const StartPlanning = defineAsyncComponent(() => import('./StartPlanning.vue'))
const TrainingIndicators = defineAsyncComponent(() => import('./TrainingIndicators.vue'))

const props = defineProps<{ ctx: AdminContext }>()
const toast = useToast()

const {
  sectionOpen,
  onlyActiveSections,
  toggleOnlyActive,
  showAllSectionsFromPill,
  isQueueOpen,
  setQueueOpen,
  isPresetActive,
  applyPreset,
  has,
  showTrainingSection,
  showFinanceSection,
  showStartSection,
  allSectionsOpen,
  toggleAllSections,
  draft,
  period,
  search,
  report,
  finance,
  startPlanCount,
  refreshTick,
  error,
  financeError,
  financeExportError,
  refreshing,
  exporting,
  groups,
  openQueueCount,
  activeSections,
  requests,
  filteredGroups,
  showRequestsSection,
  hiddenEmptyQueues,
  exportMenuItems,
  refresh,
  refreshFinance,
  download,
} = useControlCenter(props.ctx, (title, description) => {
  toast.add({ title, description, color: 'error' })
})
</script>
<template>
  <div class="space-y-5">
    <PageHeader
      accent="lilac"
      title="Leitstand"
      description="Tagesbetrieb, offene Anfragen und bestätigte Finanzwerte."
    >
      <template #actions>
        <UDropdownMenu :items="exportMenuItems" :content="{ align: 'end', sideOffset: 6 }">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            trailing-icon="i-lucide-chevron-down"
            class="rounded-full"
            aria-label="Export & Druck"
          >
            Exportieren / Drucken
          </UButton>
        </UDropdownMenu>
        <UButton to="/changes" color="neutral" variant="outline" class="rounded-full">
          Änderungsanträge
        </UButton>
        <UButton
          v-if="has('audit.read') || has('audit.activity.read')"
          to="/admin/audit"
          color="primary"
          variant="soft"
          class="rounded-full"
        >
          Aktivitätsprotokoll
        </UButton>
      </template>
    </PageHeader>
    <div class="flex flex-wrap items-end justify-between gap-3">
      <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="refresh(true)">
        <label class="grid gap-1 text-sm">Von<UInput v-model="draft.from" type="date" required /></label>
        <label class="grid gap-1 text-sm"
          >Bis (exklusiv)<UInput v-model="draft.until" type="date" required
        /></label>
        <UButton type="submit" class="rounded-full" :disabled="!validPeriod(draft) || exporting"
          >Aktualisieren</UButton
        >
      </form>
      <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Schnellauswahl Zeitraum">
        <UButton
          v-for="preset in CONTROL_PERIOD_PRESETS"
          :key="preset.id"
          type="button"
          size="sm"
          class="rounded-full"
          :color="isPresetActive(preset.id) ? 'primary' : 'neutral'"
          :variant="isPresetActive(preset.id) ? 'soft' : 'outline'"
          :disabled="exporting"
          @click="applyPreset(preset.id)"
        >
          {{ preset.label }}
        </UButton>
      </div>
    </div>
    <UAlert
      v-if="!validPeriod(draft)"
      color="warning"
      variant="subtle"
      role="alert"
      description="Bitte einen Zeitraum von 1 bis 93 Tagen wählen."
    />
    <AsyncState v-if="error && !report" :state="error" @retry="refresh(true)" />
    <AsyncState v-else-if="!report" state="loading" variant="grid" :count="6" />
    <template v-else>
      <UAlert
        v-if="error"
        color="error"
        variant="subtle"
        role="alert"
        description="Aktualisierung fehlgeschlagen. Der zuletzt geladene Stand bleibt sichtbar."
      />
      <div class="flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-muted">
          {{ invoiceDate(report.from) }} bis vor {{ invoiceDate(report.until) }} · {{ report.time_zone
          }}<span v-if="refreshing"> · Aktualisiere …</span>
        </p>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          :icon="allSectionsOpen ? 'i-lucide-chevrons-down-up' : 'i-lucide-chevrons-up-down'"
          class="rounded-full"
          @click="toggleAllSections"
        >
          {{ allSectionsOpen ? 'Alle einklappen' : 'Alle ausklappen' }}
        </UButton>
      </div>
      <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4" aria-label="Kennzahlenübersicht">
        <FinanceKpi tone="peach" label="Offene Anfragen" :value="String(report.requests.length)" />
        <FinanceKpi tone="mint" label="Offene Vorgänge" :value="String(openQueueCount)" />
        <FinanceKpi
          tone="blue"
          label="Gebuchte Finanzmonate"
          :value="
            showFinanceSection
              ? finance
                ? String(finance.months.length)
                : financeError
                  ? '–'
                  : sectionOpen.finance
                    ? '…'
                    : '–'
              : '–'
          "
        />
        <FinanceKpi
          tone="lilac"
          label="Aktive Rubriken"
          :value="String(activeSections)"
          :hint="`von ${groups.length + 1} Bereichen`"
        />
      </div>
      <ControlCenterOperationsSection
        v-model:open="sectionOpen.operations"
        v-model:search="search"
        :open-queue-count="openQueueCount"
        :active-sections="activeSections"
        :only-active-sections="onlyActiveSections"
        :show-requests-section="showRequestsSection"
        :requests="requests"
        :filtered-groups="filteredGroups"
        :hidden-empty-queues="hiddenEmptyQueues"
        :is-queue-open="isQueueOpen"
        @toggle-only-active="toggleOnlyActive"
        @show-all-sections-from-pill="showAllSectionsFromPill"
        @set-queue-open="setQueueOpen"
      />
    </template>
    <PortalDisclosure
      v-if="showTrainingSection"
      v-model:open="sectionOpen.training"
      class="rounded-2xl"
      trigger-class="rounded-2xl px-5 py-4"
      content-class="p-5"
    >
      <template #summary>
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="font-display text-lg font-semibold tracking-tight">Trainingssteuerung</h2>
          <UBadge color="neutral" variant="outline">{{
            sectionOpen.training ? 'Geöffnet' : 'Minimiert'
          }}</UBadge>
        </div>
      </template>
      <TrainingIndicators
        v-if="sectionOpen.training"
        :period="period"
        :ctx="ctx"
        :embedded="true"
        :refresh-tick="refreshTick"
      />
    </PortalDisclosure>
    <ControlCenterFinanceSection
      v-if="showFinanceSection"
      v-model:open="sectionOpen.finance"
      :finance="finance"
      :finance-error="financeError"
      :finance-export-error="financeExportError"
      :exporting="exporting"
      @download="download"
      @retry="refreshFinance"
    />
    <PortalDisclosure
      v-if="showStartSection"
      v-model:open="sectionOpen.startPlanning"
      class="rounded-2xl"
      trigger-class="rounded-2xl px-5 py-4"
      content-class="p-5"
    >
      <template #summary>
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="font-display text-lg font-semibold tracking-tight">Kursstart &amp; Zuständigkeiten</h2>
          <UBadge v-if="startPlanCount !== undefined" color="info" variant="subtle" class="tabular-nums">
            {{ startPlanCount }}
          </UBadge>
          <UBadge v-else color="neutral" variant="outline">{{
            sectionOpen.startPlanning ? 'Lädt …' : 'Minimiert'
          }}</UBadge>
        </div>
      </template>
      <StartPlanning
        v-if="sectionOpen.startPlanning"
        :ctx="ctx"
        :embedded="true"
        :refresh-tick="refreshTick"
        @loaded="startPlanCount = $event"
      />
    </PortalDisclosure>
  </div>
</template>
