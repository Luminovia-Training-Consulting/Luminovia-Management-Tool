<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  jobDirectEditErrorMessage,
  loadJobDirectEditSnapshot,
  saveJobDirectEdit,
  type JobDirectEditDraft,
  type JobDirectEditSnapshot,
} from '~/lib/job-direct-edit'
import { invalidateDomainQueries } from '~/lib/query-client'
import { accessDenied } from '~/lib/scoped-rpc'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{
  open: boolean
  jobId: string
  jobTitle?: string
  companyInternal?: boolean
}>()
const emit = defineEmits<{
  'update:open': [value: boolean]
  saved: []
}>()

const portal = usePortal()
const { session } = usePortalAuth()

const deliveryTypeItems: PortalSelectItem[] = [
  selectItem('Online', 'online'),
  selectItem('Vor Ort', 'onsite'),
]
const currencyItems: PortalSelectItem[] = [
  selectItem('EUR', 'EUR'),
  selectItem('AUD', 'AUD'),
  selectItem('USD', 'USD'),
  selectItem('CHF', 'CHF'),
]
const rateUnitItems: PortalSelectItem[] = [
  selectItem('Pauschal', 'fixed_total'),
  selectItem('Pro Tag', 'per_day'),
  selectItem('Pro Stunde', 'per_hour'),
  selectItem('Pro Unterrichtseinheit', 'per_teaching_unit'),
]

const snapshot = shallowRef<JobDirectEditSnapshot>()
const draft = ref<JobDirectEditDraft>()
const statusItems = computed<PortalSelectItem[]>(() => [
  selectItem('Entwurf', 'draft'),
  selectItem('Veröffentlicht', 'published'),
  ...(!snapshot.value?.hasConfirmedClaim ? [selectItem('Archiviert', 'archived')] : []),
])
function onDeliveryTypeChange(value: unknown) {
  if (draft.value && (value === 'online' || value === 'onsite')) draft.value.deliveryType = value
}
function onStatusChange(value: unknown) {
  if (draft.value && (value === 'draft' || value === 'published' || value === 'archived')) {
    draft.value.status = value
  }
}
function onCurrencyChange(value: unknown) {
  if (draft.value && (value === 'EUR' || value === 'AUD' || value === 'USD' || value === 'CHF')) {
    draft.value.currency = value
  }
}
function onRateUnitChange(value: unknown) {
  if (
    draft.value &&
    (value === 'fixed_total' || value === 'per_day' || value === 'per_hour' || value === 'per_teaching_unit')
  ) {
    draft.value.rateUnit = value
  }
}
const loadState = ref<'loading' | 'denied' | 'unavailable'>('loading')
const saving = ref(false)
const error = ref('')
let controller: AbortController | undefined
let attempt: { sig: string; key: string } | undefined

const canSave = computed(() => {
  if (!snapshot.value || !draft.value || saving.value) return false
  if (snapshot.value.isArchived || (!snapshot.value.canEditFull && !snapshot.value.canEditMetadata)) {
    return false
  }
  if (!draft.value.title.trim()) return false
  if (
    snapshot.value.hasConfirmedClaim &&
    !snapshot.value.metadataOnly &&
    draft.value.reason.trim().length < 5
  ) {
    return false
  }
  return true
})

const showCommercialSection = computed(() => {
  const s = snapshot.value
  if (!s || s.metadataOnly || s.isArchived || s.companyInternal) return false
  return (
    s.canEditCompensation ||
    s.canEditGross ||
    s.canEditCurrencyAndUnit ||
    s.canEditContract ||
    s.hasDailyPlatformShare
  )
})

function cloneDraft(source: JobDirectEditDraft): JobDirectEditDraft {
  return {
    ...source,
    sessions: source.sessions.map((slot) => ({ ...slot })),
  }
}

async function load() {
  controller?.abort()
  error.value = ''
  snapshot.value = undefined
  draft.value = undefined
  attempt = undefined
  if (!props.open || !props.jobId) return
  if (!portal || !session.value) {
    loadState.value = 'denied'
    return
  }
  const active = new AbortController()
  controller = active
  loadState.value = 'loading'
  try {
    const loaded = await loadJobDirectEditSnapshot(
      { client: portal, session: session.value, signal: active.signal },
      props.jobId,
      { companyInternal: props.companyInternal },
    )
    if (active.signal.aborted) return
    snapshot.value = loaded
    draft.value = cloneDraft(loaded.initial)
  } catch (cause) {
    if (!active.signal.aborted) loadState.value = accessDenied(cause) ? 'denied' : 'unavailable'
  } finally {
    if (controller === active) controller = undefined
  }
}

watch(
  [() => props.open, () => props.jobId, () => session.value?.user.id],
  ([open]) => {
    if (open) void load()
    else controller?.abort()
  },
  { immediate: true },
)
onScopeDispose(() => controller?.abort())

function close() {
  if (!saving.value) emit('update:open', false)
}

async function submit() {
  const currentSnapshot = snapshot.value
  const currentDraft = draft.value
  if (!currentSnapshot || !currentDraft || !portal || !session.value || saving.value) return
  error.value = ''
  const sig = JSON.stringify([currentSnapshot.jobId, currentSnapshot.version, currentDraft])
  if (attempt?.sig !== sig) attempt = { sig, key: safeRandomUuid() }
  const active = new AbortController()
  controller?.abort()
  controller = active
  saving.value = true
  try {
    const result = await saveJobDirectEdit(
      { client: portal, session: session.value, signal: active.signal },
      currentSnapshot,
      currentDraft,
      attempt.key,
    )
    if (active.signal.aborted) return
    if (result.changed) {
      invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
      emit('saved')
    }
    emit('update:open', false)
  } catch (cause) {
    if (!active.signal.aborted) error.value = jobDirectEditErrorMessage(cause)
  } finally {
    if (controller === active) controller = undefined
    saving.value = false
  }
}
</script>

<template>
  <UModal
    :open="props.open"
    :dismissible="!saving"
    :close="!saving"
    title="Auftrag bearbeiten"
    :description="props.jobTitle || snapshot?.initial.title || 'Auftragsdaten und Termine anpassen'"
    :ui="{
      content: 'max-h-[90dvh] w-[min(46rem,calc(100%-2rem))] max-w-none',
      body: 'min-w-0 overflow-y-auto overscroll-contain p-5',
      footer: 'flex w-full flex-wrap justify-end gap-2',
    }"
    @update:open="!$event && close()"
  >
    <template #body>
      <AsyncState v-if="!snapshot || !draft" :state="loadState" @retry="load" />
      <form v-else id="job-direct-edit-form" class="grid min-w-0 gap-4 text-sm" @submit.prevent="submit">
        <UAlert
          v-if="snapshot.isArchived"
          color="warning"
          variant="subtle"
          role="status"
          title="Archivierte Aufträge können nicht direkt bearbeitet werden."
        />
        <UAlert
          v-else-if="snapshot.metadataOnly"
          color="info"
          variant="subtle"
          role="status"
          title="Bei diesem Auftrag können derzeit nur Titel und Beschreibung direkt geändert werden."
        />
        <UAlert
          v-else-if="snapshot.hasConfirmedClaim"
          color="info"
          variant="subtle"
          role="status"
          title="Dieser Auftrag hat bereits eine bestätigte Zuweisung. Änderungen erzeugen eine Änderungsmitteilung und benachrichtigen die zugewiesene Lehrkraft."
        />
        <FieldLabel label="Titel">
          <UInput
            v-model="draft.title"
            class="w-full"
            :maxlength="200"
            required
            :disabled="saving || snapshot.isArchived"
          />
        </FieldLabel>
        <FieldLabel label="Beschreibung">
          <UTextarea
            v-model="draft.description"
            class="w-full"
            :maxlength="12000"
            :rows="4"
            :disabled="saving || snapshot.isArchived"
          />
        </FieldLabel>
        <template v-if="!snapshot.metadataOnly && !snapshot.isArchived">
          <div class="grid gap-3 sm:grid-cols-2">
            <FieldLabel
              label="Format"
              :hint="
                snapshot.hasConfirmedClaim
                  ? 'Bei bestätigter Zuweisung gesperrt.'
                  : !snapshot.canEditCourseDetails
                    ? 'Verknüpfte Kursdetails sind gesperrt.'
                    : undefined
              "
            >
              <USelect
                :model-value="draft.deliveryType"
                :items="deliveryTypeItems"
                value-key="value"
                label-key="label"
                class="w-full"
                :disabled="saving || !snapshot.canEditCourseDetails"
                @update:model-value="onDeliveryTypeChange"
              />
            </FieldLabel>
            <FieldLabel
              label="Ort / Link"
              :hint="
                snapshot.hasConfirmedClaim && draft.deliveryType === 'online'
                  ? 'Bei Änderung muss eine gültige https-URL angegeben werden.'
                  : undefined
              "
            >
              <UInput v-model="draft.location" class="w-full" :maxlength="500" :disabled="saving" />
            </FieldLabel>
          </div>
          <div class="grid gap-3 sm:grid-cols-2">
            <FieldLabel label="Annahmefrist" :hint="`Zeitzone: ${snapshot.timeZone}`">
              <UInput v-model="draft.claimDeadline" type="datetime-local" class="w-full" :disabled="saving" />
            </FieldLabel>
            <FieldLabel
              v-if="snapshot.canEditStatus"
              label="Status"
              :hint="
                snapshot.hasConfirmedClaim
                  ? 'Bei bestätigter Zuweisung nur Veröffentlichung zulässig.'
                  : undefined
              "
            >
              <USelect
                :model-value="draft.status"
                :items="statusItems"
                value-key="value"
                label-key="label"
                class="w-full"
                :disabled="saving"
                @update:model-value="onStatusChange"
              />
            </FieldLabel>
          </div>
          <section
            v-if="showCommercialSection"
            class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/30 p-3"
          >
            <h3 class="font-medium">Konditionen &amp; Vergütung</h3>
            <div v-if="snapshot.canEditCurrencyAndUnit" class="grid gap-3 sm:grid-cols-2">
              <FieldLabel label="Währung">
                <USelect
                  :model-value="draft.currency"
                  :items="currencyItems"
                  value-key="value"
                  label-key="label"
                  class="w-full"
                  :disabled="saving"
                  @update:model-value="onCurrencyChange"
                />
              </FieldLabel>
              <FieldLabel label="Abrechnungseinheit">
                <USelect
                  :model-value="draft.rateUnit"
                  :items="rateUnitItems"
                  value-key="value"
                  label-key="label"
                  class="w-full"
                  :disabled="saving"
                  @update:model-value="onRateUnitChange"
                />
              </FieldLabel>
            </div>
            <div v-if="snapshot.canEditCompensation" class="grid gap-3 sm:grid-cols-2">
              <FieldLabel
                :label="
                  draft.rateUnit === 'fixed_total'
                    ? `Pauschalhonorar (${draft.currency})`
                    : `Honorarsatz (${draft.currency})`
                "
                :hint="
                  snapshot.compensationCap
                    ? `Max. ${snapshot.compensationCap.amount.toFixed(2)} ${snapshot.compensationCap.currency}`
                    : undefined
                "
              >
                <UInput
                  :model-value="draft.amount"
                  type="number"
                  step="0.01"
                  min="0"
                  inputmode="decimal"
                  class="w-full"
                  :disabled="saving"
                  @update:model-value="draft.amount = String($event ?? '')"
                />
              </FieldLabel>
              <FieldLabel
                v-if="draft.rateUnit !== 'fixed_total'"
                :label="`Gesamthonorar (${draft.currency})`"
                :hint="
                  snapshot.compensationCap
                    ? `Max. ${snapshot.compensationCap.total_amount.toFixed(2)} ${snapshot.compensationCap.currency}`
                    : undefined
                "
              >
                <UInput
                  :model-value="draft.totalAmount"
                  type="number"
                  step="0.01"
                  min="0"
                  inputmode="decimal"
                  class="w-full"
                  :disabled="saving"
                  @update:model-value="draft.totalAmount = String($event ?? '')"
                />
              </FieldLabel>
            </div>
            <div v-if="snapshot.canEditGross" class="grid gap-3 sm:grid-cols-2">
              <FieldLabel
                :label="
                  draft.rateUnit === 'fixed_total'
                    ? `Brutto pauschal (${draft.currency})`
                    : `Bruttosatz (${draft.currency})`
                "
              >
                <UInput
                  :model-value="draft.grossAmount"
                  type="number"
                  step="0.01"
                  min="0"
                  inputmode="decimal"
                  class="w-full"
                  :disabled="saving"
                  @update:model-value="draft.grossAmount = String($event ?? '')"
                />
              </FieldLabel>
              <FieldLabel
                v-if="draft.rateUnit !== 'fixed_total'"
                :label="`Brutto gesamt (${draft.currency})`"
              >
                <UInput
                  :model-value="draft.grossTotalAmount"
                  type="number"
                  step="0.01"
                  min="0"
                  inputmode="decimal"
                  class="w-full"
                  :disabled="saving"
                  @update:model-value="draft.grossTotalAmount = String($event ?? '')"
                />
              </FieldLabel>
            </div>
            <FieldLabel
              v-if="snapshot.hasDailyPlatformShare"
              :label="`Plattformanteil pro Tag (${draft.currency})`"
              hint="Leer lassen, um die Standardprovision zu verwenden."
            >
              <UInput
                :model-value="draft.dailyPlatformShare"
                type="number"
                step="0.01"
                min="0"
                inputmode="decimal"
                class="w-full"
                :disabled="saving"
                @update:model-value="draft.dailyPlatformShare = String($event ?? '')"
              />
            </FieldLabel>
            <UCheckbox
              v-if="snapshot.canEditContract"
              :model-value="draft.requiresContract"
              label="Schriftlicher Vertrag erforderlich"
              :disabled="saving"
              @update:model-value="draft.requiresContract = $event === true"
            />
          </section>
          <FieldLabel label="Bedingungen">
            <UTextarea v-model="draft.terms" class="w-full" :maxlength="12000" :rows="4" :disabled="saving" />
          </FieldLabel>
          <section v-if="snapshot.canEditSchedule" class="grid gap-2">
            <h3 class="font-medium">Termine</h3>
            <CourseSessionFields v-model="draft.sessions" :time-zone="snapshot.timeZone" />
          </section>
          <FieldLabel
            :label="snapshot.hasConfirmedClaim ? 'Begründung (mind. 5 Zeichen)' : 'Begründung (optional)'"
            :hint="
              snapshot.hasConfirmedClaim
                ? 'Wird im Änderungsprotokoll und in der Benachrichtigung an die Lehrkraft festgehalten.'
                : undefined
            "
          >
            <UTextarea
              v-model="draft.reason"
              class="w-full"
              :required="snapshot.hasConfirmedClaim"
              :minlength="snapshot.hasConfirmedClaim ? 5 : undefined"
              :maxlength="2000"
              :rows="2"
              :disabled="saving"
            />
          </FieldLabel>
        </template>
        <UAlert v-if="error" color="error" variant="subtle" role="alert" :title="error" />
      </form>
    </template>
    <template #footer>
      <UButton type="button" color="neutral" variant="outline" :disabled="saving" @click="close"
        >Abbrechen</UButton
      >
      <UButton
        v-if="snapshot && !snapshot.isArchived"
        type="submit"
        form="job-direct-edit-form"
        :disabled="!canSave"
      >
        {{ saving ? 'Wird gespeichert …' : 'Speichern' }}
      </UButton>
    </template>
  </UModal>
</template>
