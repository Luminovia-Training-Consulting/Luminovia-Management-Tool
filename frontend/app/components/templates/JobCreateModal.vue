<script setup lang="ts">
import { computed, onScopeDispose } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import JobCreateDraftsBar from '~/components/organisms/JobCreateDraftsBar.vue'
import JobCreatePricingFields from '~/components/organisms/JobCreatePricingFields.vue'
import JobCreateQuotePreview from '~/components/organisms/JobCreateQuotePreview.vue'
import {
  currencyItems,
  deliveryItems,
  rateUnitItems,
  statusItems,
  useJobCreateForm,
} from '~/composables/jobs/useJobCreateForm'
import { formatDateTimeDe } from '~/lib/format-cache'
import { fromSelectValue, toSelectValue } from '~/lib/select-items'

const props = withDefaults(
  defineProps<{
    courseRunId?: string | null
    initialOrganisationId?: string | null
  }>(),
  {
    courseRunId: null,
    initialOrganisationId: null,
  },
)

const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ created: [jobId: string] }>()

const {
  loadState,
  ready,
  saving,
  formError,
  reloadTick,
  runDefaults,
  companies,
  topics,
  draft,
  presets,
  presetsLoading,
  presetsError,
  selectedPresetId,
  appliedPreset,
  creatorDrafts,
  selectedDraftId,
  activeDraftId,
  activeDraftRevision,
  draftsLoading,
  draftsBusy,
  draftsError,
  draftsNotice,
  isCourseRun,
  showGrossMode,
  showPresets,
  creationMode,
  creationModeItems,
  shareModeItems,
  companyItems,
  estimatedTotal,
  quotePreview,
  ensurePresets,
  refreshDrafts,
  loadDraftById,
  saveDraft,
  duplicateDraft,
  discardDraft,
  clearActiveDraft,
  onApplyPreset,
  onClearPreset,
  applySuggestedTotal,
  toggleTopic,
  setCreationMode,
  setCurrency,
  setRateUnit,
  setDelivery,
  setStatus,
  setShareMode,
  submit,
  dispose,
} = useJobCreateForm({
  open: () => open.value,
  courseRunId: () => props.courseRunId,
  initialOrganisationId: () => props.initialOrganisationId,
  onCreated: (jobId) => emit('created', jobId),
  onClose: () => {
    open.value = false
  },
})

const modalDescription = computed(() => {
  if (isCourseRun.value) {
    return 'Übernimmt Termine, Kunde und Zeitzone direkt aus dem Kursdurchlauf.'
  }
  if (creationMode.value === 'standard') {
    return 'Erstellt einen einfachen Netto-Einzelauftrag (create_job).'
  }
  if (creationMode.value === 'commission') {
    return 'Erstellt einen Einzelauftrag mit Provisions- bzw. Bruttopreismodell (create_commission_job).'
  }
  return 'Erstellt einen neuen Einzelauftrag mit Kapazität 1.'
})

onScopeDispose(dispose)
</script>

<template>
  <UModal
    v-model:open="open"
    :dismissible="!saving"
    :title="isCourseRun ? 'Auftrag aus Kursdurchlauf erstellen' : 'Neuen Auftrag erstellen'"
    :description="modalDescription"
    :ui="{
      content:
        'max-h-[92dvh] w-[min(48rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-calendar-peach',
      header: 'surface-hero tone-peach',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
  >
    <template #body>
      <AsyncState v-if="!ready" :state="loadState" @retry="reloadTick++" />
      <form v-else class="grid min-w-0 gap-4 text-sm" @submit.prevent="void submit()">
        <JobCreateDraftsBar
          v-model="selectedDraftId"
          :drafts="creatorDrafts"
          :active-draft-id="activeDraftId"
          :active-draft-revision="activeDraftRevision"
          :loading="draftsLoading"
          :busy="draftsBusy"
          :error="draftsError"
          :notice="draftsNotice"
          :disabled="saving"
          @refresh="void refreshDrafts()"
          @load="(id) => void loadDraftById(id)"
          @save="void saveDraft()"
          @duplicate="void duplicateDraft()"
          @discard="void discardDraft()"
          @clear="clearActiveDraft"
        />

        <UAlert
          v-if="runDefaults"
          color="neutral"
          variant="subtle"
          icon="i-lucide-calendar-clock"
          :title="runDefaults.customer_name || 'Kursdurchlauf'"
        >
          <template #description>
            <p class="tabular-nums">
              {{ runDefaults.sessions.length }} Termin(e) ·
              {{ runDefaults.delivery_type === 'onsite' ? 'Vor Ort' : 'Online' }} ·
              {{ runDefaults.time_zone }}
            </p>
            <p v-if="runDefaults.sessions[0]" class="text-xs text-muted tabular-nums">
              Start: {{ formatDateTimeDe(runDefaults.sessions[0].starts_at, runDefaults.time_zone) }}
            </p>
          </template>
        </UAlert>

        <template v-else>
          <div class="grid gap-3 sm:grid-cols-2">
            <FieldLabel v-if="companies.length" label="Organisation">
              <USelect
                :model-value="toSelectValue(draft.organisationId)"
                :items="companyItems"
                value-key="value"
                label-key="label"
                :disabled="saving"
                class="w-full"
                @update:model-value="(v) => (draft.organisationId = fromSelectValue(v))"
              />
            </FieldLabel>
            <FieldLabel v-if="!draft.organisationId" label="Kundenname *">
              <UInput
                v-model="draft.customerName"
                :maxlength="200"
                required
                :disabled="saving"
                placeholder="z. B. Muster GmbH"
                class="w-full"
              />
            </FieldLabel>
          </div>
        </template>

        <FieldLabel label="Titel *">
          <UInput
            v-model="draft.title"
            :maxlength="200"
            required
            :disabled="saving"
            placeholder="Kurstitel / Auftragsbezeichnung"
            class="w-full"
          />
        </FieldLabel>

        <FieldLabel label="Beschreibung">
          <UTextarea
            v-model="draft.description"
            :maxlength="12000"
            :rows="3"
            :disabled="saving"
            class="w-full"
          />
        </FieldLabel>

        <template v-if="!runDefaults">
          <div class="grid gap-3 sm:grid-cols-3">
            <FieldLabel label="Durchführungsart">
              <USelect
                :model-value="draft.deliveryType"
                :items="deliveryItems"
                value-key="value"
                label-key="label"
                :disabled="saving"
                class="w-full"
                @update:model-value="setDelivery"
              />
            </FieldLabel>
            <FieldLabel label="Ort / Plattform">
              <UInput v-model="draft.location" :maxlength="500" :disabled="saving" class="w-full" />
            </FieldLabel>
            <FieldLabel label="Zeitzone (IANA) *">
              <UInput
                v-model="draft.timeZone"
                :maxlength="128"
                required
                :disabled="saving"
                placeholder="Europe/Berlin"
                class="w-full"
              />
            </FieldLabel>
          </div>

          <CourseSessionFields v-model="draft.sessions" :time-zone="draft.timeZone" :disabled="saving" />

          <div v-if="topics.length" class="grid gap-2">
            <span class="text-xs font-medium text-muted"> Themen ({{ draft.topicIds.length }}/20) </span>
            <div class="flex flex-wrap gap-1.5">
              <UButton
                v-for="topic in topics"
                :key="topic.id"
                type="button"
                size="xs"
                class="rounded-full"
                :color="draft.topicIds.includes(topic.id) ? 'primary' : 'neutral'"
                :variant="draft.topicIds.includes(topic.id) ? 'solid' : 'outline'"
                :aria-pressed="draft.topicIds.includes(topic.id)"
                :disabled="saving || (!draft.topicIds.includes(topic.id) && draft.topicIds.length >= 20)"
                @click="toggleTopic(topic.id)"
              >
                {{ topic.label_de || topic.label_en }}
              </UButton>
            </div>
          </div>
        </template>

        <USeparator />

        <USwitch
          v-if="
            (runDefaults && runDefaults.has_company_lecturers && !runDefaults.company_only_course) ||
            (!runDefaults && draft.organisationId)
          "
          v-model="draft.ownLecturersOnly"
          label="Nur eigene Dozierende der Organisation (intern)"
          :disabled="saving"
        />

        <JobCreatePricingFields
          v-model:selected-preset-id="selectedPresetId"
          :draft="draft"
          :is-course-run="isCourseRun"
          :show-gross-mode="showGrossMode"
          :show-presets="showPresets"
          :saving="saving"
          :creation-mode-items="creationModeItems"
          :currency-items="currencyItems"
          :rate-unit-items="rateUnitItems"
          :share-mode-items="shareModeItems"
          :presets="presets"
          :presets-loading="presetsLoading"
          :presets-error="presetsError"
          :applied-preset="appliedPreset"
          :estimated-total="estimatedTotal"
          @set-creation-mode="setCreationMode"
          @set-currency="setCurrency"
          @set-rate-unit="setRateUnit"
          @set-share-mode="setShareMode"
          @update-rate="(v) => (draft.rate = v)"
          @update-total="(v) => (draft.total = v)"
          @update-share-value="(v) => (draft.shareValue = v)"
          @apply-suggested-total="applySuggestedTotal"
          @open-presets="void ensurePresets()"
          @retry-presets="void ensurePresets(true)"
          @apply-preset="onApplyPreset"
          @clear-preset="onClearPreset"
        />

        <JobCreateQuotePreview v-if="quotePreview" :preview="quotePreview" />

        <USeparator />

        <div class="grid gap-3 sm:grid-cols-2">
          <FieldLabel label="Status">
            <USelect
              :model-value="draft.status"
              :items="statusItems"
              value-key="value"
              label-key="label"
              :disabled="saving"
              class="w-full"
              @update:model-value="setStatus"
            />
          </FieldLabel>
          <FieldLabel label="Annahmefrist (optional)">
            <UInput v-model="draft.claimDeadline" type="datetime-local" :disabled="saving" class="w-full" />
          </FieldLabel>
        </div>

        <USwitch
          v-if="!draft.ownLecturersOnly"
          v-model="draft.requiresContract"
          label="Vertrag vor Annahme erforderlich"
          :disabled="saving"
        />

        <FieldLabel label="Auftragsbedingungen">
          <UTextarea
            v-model="draft.terms"
            :maxlength="isCourseRun ? 10000 : 12000"
            :rows="2"
            :disabled="saving"
            class="w-full"
          />
        </FieldLabel>

        <UAlert v-if="formError" color="error" variant="subtle" role="alert" :description="formError" />

        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="saving"
            @click="open = false"
          >
            Abbrechen
          </UButton>
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            icon="i-lucide-plus"
            class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
            :loading="saving"
          >
            Auftrag erstellen
          </UButton>
        </div>
      </form>
    </template>
  </UModal>
</template>
