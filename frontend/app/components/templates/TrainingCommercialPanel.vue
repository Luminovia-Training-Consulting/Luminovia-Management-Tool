<script setup lang="ts">
import { onScopeDispose } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import TrainingCommercialPresetPicker from '~/components/organisms/TrainingCommercialPresetPicker.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  allBasisItems,
  breakdownColumns,
  componentNeedsReason,
  createTrainingCommercialState,
  kindItems,
  physicalBasisItems,
  treatmentItems,
} from '~/lib/training-commercial-form'
import {
  allowsSessionRates,
  usesAgreedRate,
  usesManualQuantity,
  type TrainingComponent,
} from '~/lib/training-price'

const props = defineProps<{ jobId: string; zone: string }>()
const emit = defineEmits<{ saved: [] }>()

const client = usePortal()
const { session, authenticated } = usePortalAuth()
const state = createTrainingCommercialState({
  client,
  session: () => session.value,
  authenticated: () => authenticated.value,
  jobId: () => props.jobId,
  zone: () => props.zone,
  onSaved: () => emit('saved'),
})

onScopeDispose(state.dispose)
</script>

<template>
  <PortalDisclosure
    v-model:open="state.open.value"
    label="Zuschläge und Zusatzhonorare"
    content-class="grid gap-3 text-sm"
  >
    <UAlert
      v-if="state.savedNotice.value"
      color="success"
      variant="subtle"
      role="status"
      title="Vergütung gespeichert."
    />
    <AsyncState
      v-if="state.offer.value === undefined"
      :state="state.loadState.value"
      @retry="state.reloadTick.value++"
    />
    <p v-else-if="state.offer.value === null" class="text-muted">
      Zusatzbeträge sind für diesen Auftrag nicht konfigurierbar.
    </p>
    <template v-else>
      <p class="text-xs text-muted">
        Vor-Ort-Pauschalen, Reisekosten und bezahlte Vorbereitung werden bei der Zusage festgeschrieben.
      </p>

      <div
        v-for="card in state.projectionCards.value"
        :key="card.key"
        class="grid gap-2 rounded-xl border border-hairline p-3"
        :class="card.muted ? 'bg-surface-muted/40' : ''"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h4 class="font-medium">{{ card.title }}</h4>
          <UBadge :color="card.color" variant="subtle" class="tabular-nums">{{ card.badge }}</UBadge>
        </div>
        <UTable :data="card.rows" :columns="breakdownColumns" class="w-full">
          <template #label-cell="{ row }">
            <span :class="row.original.emphasis ? 'font-semibold' : ''">{{ row.original.label }}</span>
          </template>
          <template #customer-cell="{ row }">
            <span class="tabular-nums" :class="row.original.emphasis ? 'font-semibold' : ''">{{
              state.formatAmount(row.original.customer)
            }}</span>
          </template>
          <template #lecturer-cell="{ row }">
            <span class="tabular-nums" :class="row.original.emphasis ? 'font-semibold' : ''">{{
              state.formatAmount(row.original.lecturer)
            }}</span>
          </template>
          <template #platform-cell="{ row }">
            <span class="tabular-nums" :class="row.original.emphasis ? 'font-semibold' : ''">{{
              state.formatAmount(row.original.platform)
            }}</span>
          </template>
        </UTable>
      </div>

      <template v-if="!state.editing.value && !state.offer.value.preview">
        <UAlert
          v-if="state.offer.value.plan && state.offer.value.editable"
          color="warning"
          variant="subtle"
          role="status"
          description="Der Terminplan hat sich geändert. Prüfe die gespeicherte Konfiguration."
        />
        <p v-else-if="!state.offer.value.plan" class="text-muted">
          Für diesen Auftrag sind keine Zusatzbeträge hinterlegt.
        </p>
      </template>

      <div v-if="state.offer.value.editable" class="flex flex-wrap gap-2">
        <UButton
          v-if="!state.editing.value"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-sliders-horizontal"
          class="rounded-full"
          @click="state.startEdit()"
        >
          Zuschläge bearbeiten
        </UButton>
        <UButton
          v-else
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          @click="state.closeEdit()"
        >
          Schließen
        </UButton>
      </div>

      <div v-if="state.editing.value && state.draft.value" class="grid gap-3 border-t border-hairline pt-3">
        <TrainingCommercialPresetPicker
          v-model="state.selectedPresetId.value"
          v-model:preset-name="state.presetName.value"
          :presets="state.presets.value"
          :currency="state.offer.value.currency"
          :applied-name="state.appliedPresetName.value"
          :loading="state.presetsLoading.value"
          :error="state.presetsError.value"
          :disabled="state.busy.value"
          :saving="state.presetBusy.value"
          :manageable="true"
          :can-save-preset="state.canSavePreset.value"
          :feedback="state.presetFeedback.value"
          @open="void state.ensurePresets()"
          @retry="void state.ensurePresets(true)"
          @apply="state.onApplyPreset"
          @clear="state.onClearPreset"
          @save-new="(name) => void state.onSavePreset(name)"
          @update-preset="(preset, name) => void state.onSavePreset(name, preset)"
          @archive="(preset) => void state.onArchivePreset(preset)"
        />

        <FieldLabel label="Minuten je Unterrichtseinheit" hint="1 bis 1.440 Minuten.">
          <UInput
            :model-value="String(state.draft.value.configuration.unit_minutes)"
            type="number"
            min="1"
            max="1440"
            step="1"
            :disabled="state.busy.value"
            class="w-full sm:max-w-48"
            @update:model-value="state.onUnitMinutesChange"
          />
        </FieldLabel>

        <PortalDisclosure
          v-if="state.offer.value.sessions.length"
          label="Unbezahlte Pausen"
          content-class="grid gap-3 sm:grid-cols-2"
        >
          <FieldLabel
            v-for="slot in state.offer.value.sessions"
            :key="slot.id"
            :label="`${state.formatSlot(slot.starts_at)} · Pause (Min.)`"
          >
            <UInput
              type="number"
              min="0"
              step="1"
              :disabled="state.busy.value"
              :model-value="String(state.draft.value.unpaid_breaks[slot.id] ?? 0)"
              class="w-full"
              @update:model-value="state.updateBreak(slot.id, $event)"
            />
          </FieldLabel>
        </PortalDisclosure>

        <div
          v-for="(line, index) in state.draft.value.configuration.components"
          :key="index"
          class="grid gap-3 rounded-xl border border-hairline p-3"
        >
          <div class="flex items-center justify-between gap-2">
            <h5 class="font-medium">Baustein {{ index + 1 }}</h5>
            <UButton
              color="error"
              variant="ghost"
              size="xs"
              icon="i-lucide-trash-2"
              class="rounded-full"
              :disabled="state.busy.value"
              @click="state.removeLine(index)"
            >
              Entfernen
            </UButton>
          </div>
          <div class="grid gap-3 sm:grid-cols-3">
            <FieldLabel label="Art">
              <USelect
                :model-value="line.kind"
                :items="kindItems"
                value-key="value"
                label-key="label"
                :disabled="state.busy.value"
                class="w-full"
                @update:model-value="(v) => state.updateLine(index, { kind: v as TrainingComponent['kind'] })"
              />
            </FieldLabel>
            <FieldLabel :label="line.kind === 'other' ? 'Bezeichnung *' : 'Bezeichnung'">
              <UInput
                :model-value="line.label"
                :maxlength="160"
                :disabled="state.busy.value"
                class="w-full"
                @update:model-value="(v) => state.updateLine(index, { label: String(v ?? '') })"
              />
            </FieldLabel>
            <FieldLabel label="Berechnungsgrundlage">
              <USelect
                :model-value="line.basis"
                :items="line.kind === 'on_site' ? physicalBasisItems : allBasisItems"
                value-key="value"
                label-key="label"
                :disabled="state.busy.value"
                class="w-full"
                @update:model-value="
                  (v) => state.updateLine(index, { basis: v as TrainingComponent['basis'] })
                "
              />
            </FieldLabel>
            <FieldLabel :label="`Kundensatz (${state.offer.value.currency})`">
              <UInput
                :model-value="line.customer_rate"
                inputmode="decimal"
                :disabled="state.busy.value"
                class="w-full"
                @update:model-value="(v) => state.updateLine(index, { customer_rate: String(v ?? '') })"
              />
            </FieldLabel>
            <FieldLabel label="Aufteilung">
              <USelect
                :model-value="line.treatment"
                :items="treatmentItems"
                value-key="value"
                label-key="label"
                :disabled="state.busy.value"
                class="w-full"
                @update:model-value="
                  (v) => state.updateLine(index, { treatment: v as TrainingComponent['treatment'] })
                "
              />
            </FieldLabel>
            <FieldLabel
              v-if="usesAgreedRate(line.treatment)"
              :label="line.treatment === 'custom' ? 'Honorar je Einheit' : 'Fester Plattformbetrag'"
            >
              <UInput
                :model-value="line.agreed_rate ?? ''"
                inputmode="decimal"
                :disabled="state.busy.value"
                class="w-full"
                @update:model-value="(v) => state.updateLine(index, { agreed_rate: String(v ?? '') })"
              />
            </FieldLabel>
            <FieldLabel v-if="usesManualQuantity(line.basis)" label="Vereinbarte Menge">
              <UInput
                :model-value="line.quantity ?? ''"
                inputmode="decimal"
                :disabled="state.busy.value"
                class="w-full"
                @update:model-value="(v) => state.updateLine(index, { quantity: String(v ?? '') })"
              />
            </FieldLabel>
          </div>
          <PortalDisclosure
            v-if="allowsSessionRates(line) && state.physicalSessions.value.length"
            label="Abweichende Vor-Ort-Terminpreise"
            content-class="grid gap-3 sm:grid-cols-2"
          >
            <FieldLabel
              v-for="slot in state.physicalSessions.value"
              :key="slot.id"
              :label="`${state.formatSlot(slot.starts_at)} (${state.offer.value.currency})`"
            >
              <UInput
                :model-value="line.session_rates?.[slot.id] ?? ''"
                inputmode="decimal"
                placeholder="Standardpreis"
                :disabled="state.busy.value"
                class="w-full"
                @update:model-value="(v) => state.updateSessionRate(index, slot.id, String(v ?? ''))"
              />
            </FieldLabel>
          </PortalDisclosure>
          <FieldLabel v-if="componentNeedsReason(line)" label="Begründung *">
            <UTextarea
              :model-value="line.reason"
              :maxlength="500"
              :rows="2"
              :disabled="state.busy.value"
              class="w-full"
              @update:model-value="(v) => state.updateLine(index, { reason: String(v ?? '') })"
            />
          </FieldLabel>
        </div>

        <UAlert
          v-if="state.formError.value"
          color="error"
          variant="subtle"
          role="alert"
          :description="state.formError.value"
        />

        <div v-if="state.reviewCard.value" class="grid gap-2 rounded-xl border border-hairline p-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h4 class="font-medium">{{ state.reviewCard.value.title }}</h4>
            <UBadge color="neutral" variant="subtle" class="tabular-nums">{{
              state.reviewCard.value.badge
            }}</UBadge>
          </div>
          <p v-if="state.reviewCard.value.note" class="text-xs text-muted">
            {{ state.reviewCard.value.note }}
          </p>
          <UTable :data="state.reviewCard.value.rows" :columns="breakdownColumns" class="w-full">
            <template #customer-cell="{ row }">
              <span class="tabular-nums">{{ state.formatAmount(row.original.customer) }}</span>
            </template>
            <template #lecturer-cell="{ row }">
              <span class="tabular-nums">{{ state.formatAmount(row.original.lecturer) }}</span>
            </template>
            <template #platform-cell="{ row }">
              <span class="tabular-nums">{{ state.formatAmount(row.original.platform) }}</span>
            </template>
          </UTable>
        </div>

        <div class="flex flex-wrap gap-2">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-plus"
            class="rounded-full"
            :disabled="state.busy.value || state.draft.value.configuration.components.length >= 24"
            @click="state.addLine()"
          >
            Baustein hinzufügen
          </UButton>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :loading="state.busy.value"
            @click="void state.onReview()"
          >
            Beträge prüfen
          </UButton>
          <UButton
            color="primary"
            variant="solid"
            size="sm"
            class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
            :loading="state.busy.value"
            :disabled="state.busy.value || !state.reviewMatches.value"
            @click="void state.onSave()"
          >
            Vergütung übernehmen
          </UButton>
        </div>
      </div>
    </template>
  </PortalDisclosure>
</template>
