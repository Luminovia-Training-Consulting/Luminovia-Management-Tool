<script setup lang="ts">
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import TrainingCommercialPresetPicker from '~/components/organisms/TrainingCommercialPresetPicker.vue'
import type { JobCreateDraft, JobCreateMode } from '~/lib/job-create'
import type { PortalSelectItem } from '~/lib/select-items'
import type { CommercialPreset } from '~/lib/training-price'

defineProps<{
  draft: JobCreateDraft
  isCourseRun: boolean
  showGrossMode: boolean
  showPresets: boolean
  saving: boolean
  creationModeItems: PortalSelectItem[]
  currencyItems: PortalSelectItem[]
  rateUnitItems: PortalSelectItem[]
  shareModeItems: PortalSelectItem[]
  presets: readonly CommercialPreset[]
  presetsLoading: boolean
  presetsError: string
  appliedPreset: CommercialPreset | null
  estimatedTotal: number | null
}>()

const selectedPresetId = defineModel<string>('selectedPresetId', { required: true })

const emit = defineEmits<{
  setCreationMode: [value: unknown]
  setCurrency: [value: unknown]
  setRateUnit: [value: unknown]
  setShareMode: [value: unknown]
  updateRate: [value: string]
  updateTotal: [value: string]
  updateShareValue: [value: string]
  applySuggestedTotal: []
  openPresets: []
  retryPresets: []
  applyPreset: [preset: CommercialPreset]
  clearPreset: []
}>()

const modeHints: Record<JobCreateMode, string> = {
  capacity: 'Einzelauftrag mit Kapazität 1 (Abrechnung je Position). Unterstützt Brutto, Netto oder Intern.',
  standard: 'Einfacher Netto-Einzelauftrag ohne Bruttopreis-/Provisionsmodell.',
  commission: 'Einzelauftrag mit explizitem Provisions- bzw. Bruttopreismodell und Wiederholungsschutz.',
}
</script>

<template>
  <div class="grid gap-3">
    <FieldLabel
      v-if="!isCourseRun"
      label="Erstellungsmodus"
      :hint="modeHints[draft.creationMode ?? 'capacity']"
    >
      <USelect
        :model-value="draft.creationMode ?? 'capacity'"
        :items="creationModeItems"
        value-key="value"
        label-key="label"
        :disabled="saving"
        class="w-full"
        @update:model-value="emit('setCreationMode', $event)"
      />
    </FieldLabel>

    <template v-if="!draft.ownLecturersOnly">
      <TrainingCommercialPresetPicker
        v-if="showPresets"
        v-model="selectedPresetId"
        :presets="presets"
        :currency="draft.currency"
        :applied-name="appliedPreset?.name ?? ''"
        :loading="presetsLoading"
        :error="presetsError"
        :disabled="saving"
        :hint="
          isCourseRun
            ? 'Die gewählte Vorlage wird beim Erstellen fest mit dem Auftrag verknüpft.'
            : 'Grundhonorar, Einheit und Währung werden übernommen. Zusatzbausteine können anschließend in den Auftragsdetails gespeichert werden.'
        "
        @open="emit('openPresets')"
        @retry="emit('retryPresets')"
        @apply="emit('applyPreset', $event)"
        @clear="emit('clearPreset')"
      />

      <div class="grid gap-3 sm:grid-cols-2">
        <FieldLabel label="Währung">
          <USelect
            :model-value="draft.currency"
            :items="currencyItems"
            value-key="value"
            label-key="label"
            :disabled="saving"
            class="w-full"
            @update:model-value="emit('setCurrency', $event)"
          />
        </FieldLabel>
        <FieldLabel label="Vergütungseinheit">
          <USelect
            :model-value="draft.rateUnit"
            :items="rateUnitItems"
            value-key="value"
            label-key="label"
            :disabled="saving"
            class="w-full"
            @update:model-value="emit('setRateUnit', $event)"
          />
        </FieldLabel>
        <FieldLabel :label="`${showGrossMode ? 'Kundenpreis' : 'Honorar'} je Einheit *`">
          <UInput
            :model-value="draft.rate"
            inputmode="decimal"
            required
            :disabled="saving"
            class="w-full"
            @update:model-value="emit('updateRate', String($event ?? ''))"
          />
        </FieldLabel>
        <FieldLabel
          v-if="draft.rateUnit !== 'fixed_total'"
          :label="`${showGrossMode ? 'Kundenpreis' : 'Honorar'} gesamt *`"
        >
          <div class="flex gap-2">
            <UInput
              :model-value="draft.total"
              inputmode="decimal"
              required
              :disabled="saving"
              class="w-full"
              @update:model-value="emit('updateTotal', String($event ?? ''))"
            />
            <UButton
              v-if="estimatedTotal !== null"
              type="button"
              size="xs"
              color="neutral"
              variant="outline"
              class="shrink-0 rounded-full"
              :disabled="saving"
              @click="emit('applySuggestedTotal')"
            >
              ≈ {{ estimatedTotal }}
            </UButton>
          </div>
        </FieldLabel>
      </div>

      <div v-if="showGrossMode" class="grid gap-3 sm:grid-cols-2">
        <FieldLabel label="Plattformanteil-Modell">
          <USelect
            :model-value="draft.shareMode"
            :items="shareModeItems"
            value-key="value"
            label-key="label"
            :disabled="saving"
            class="w-full"
            @update:model-value="emit('setShareMode', $event)"
          />
        </FieldLabel>
        <FieldLabel
          v-if="draft.shareMode !== 'default'"
          :label="`Plattformanteil (${draft.shareMode === 'percent' ? '%' : draft.currency}) *`"
        >
          <UInput
            :model-value="draft.shareValue"
            inputmode="decimal"
            required
            :disabled="saving"
            class="w-full"
            @update:model-value="emit('updateShareValue', String($event ?? ''))"
          />
        </FieldLabel>
      </div>
    </template>
  </div>
</template>
