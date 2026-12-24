<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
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

const snapshot = shallowRef<JobDirectEditSnapshot>()
const draft = ref<JobDirectEditDraft>()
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
  if (attempt?.sig !== sig) attempt = { sig, key: crypto.randomUUID() }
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
  <Dialog
    :open="props.open"
    class="max-h-[90dvh] w-[min(46rem,calc(100%-2rem))]"
    title="Auftrag bearbeiten"
    :description="props.jobTitle || snapshot?.initial.title || 'Auftragsdaten und Termine anpassen'"
    @update:open="!$event && close()"
  >
    <AsyncState v-if="!snapshot || !draft" :state="loadState" @retry="load" />
    <form v-else id="job-direct-edit-form" class="grid min-w-0 gap-4 text-sm" @submit.prevent="submit">
      <Alert v-if="snapshot.isArchived" tone="warning">
        Archivierte Aufträge können nicht direkt bearbeitet werden.
      </Alert>
      <Alert v-else-if="snapshot.metadataOnly" tone="info">
        Bei diesem Auftrag können derzeit nur Titel und Beschreibung direkt geändert werden.
      </Alert>
      <Alert v-else-if="snapshot.hasConfirmedClaim" tone="info">
        Dieser Auftrag hat bereits eine bestätigte Zuweisung. Änderungen erzeugen eine Änderungsmitteilung und
        benachrichtigen die zugewiesene Lehrkraft.
      </Alert>
      <FieldLabel label="Titel">
        <Input v-model="draft.title" maxlength="200" required :disabled="saving || snapshot.isArchived" />
      </FieldLabel>
      <FieldLabel label="Beschreibung">
        <Textarea
          v-model="draft.description"
          maxlength="12000"
          rows="4"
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
            <Select v-model="draft.deliveryType" :disabled="saving || !snapshot.canEditCourseDetails">
              <option value="online">Online</option>
              <option value="onsite">Vor Ort</option>
            </Select>
          </FieldLabel>
          <FieldLabel
            label="Ort / Link"
            :hint="
              snapshot.hasConfirmedClaim && draft.deliveryType === 'online'
                ? 'Bei Änderung muss eine gültige https-URL angegeben werden.'
                : undefined
            "
          >
            <Input v-model="draft.location" maxlength="500" :disabled="saving" />
          </FieldLabel>
        </div>
        <div class="grid gap-3 sm:grid-cols-2">
          <FieldLabel label="Annahmefrist" :hint="`Zeitzone: ${snapshot.timeZone}`">
            <Input v-model="draft.claimDeadline" type="datetime-local" :disabled="saving" />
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
            <Select v-model="draft.status" :disabled="saving">
              <option value="draft">Entwurf</option>
              <option value="published">Veröffentlicht</option>
              <option v-if="!snapshot.hasConfirmedClaim" value="archived">Archiviert</option>
            </Select>
          </FieldLabel>
        </div>
        <section
          v-if="showCommercialSection"
          class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/30 p-3"
        >
          <h3 class="font-medium">Konditionen &amp; Vergütung</h3>
          <div v-if="snapshot.canEditCurrencyAndUnit" class="grid gap-3 sm:grid-cols-2">
            <FieldLabel label="Währung">
              <Select v-model="draft.currency" :disabled="saving">
                <option value="EUR">EUR</option>
                <option value="AUD">AUD</option>
                <option value="USD">USD</option>
                <option value="CHF">CHF</option>
              </Select>
            </FieldLabel>
            <FieldLabel label="Abrechnungseinheit">
              <Select v-model="draft.rateUnit" :disabled="saving">
                <option value="fixed_total">Pauschal</option>
                <option value="per_day">Pro Tag</option>
                <option value="per_hour">Pro Stunde</option>
                <option value="per_teaching_unit">Pro Unterrichtseinheit</option>
              </Select>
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
              <Input
                v-model="draft.amount"
                type="number"
                step="0.01"
                min="0"
                inputmode="decimal"
                :disabled="saving"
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
              <Input
                v-model="draft.totalAmount"
                type="number"
                step="0.01"
                min="0"
                inputmode="decimal"
                :disabled="saving"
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
              <Input
                v-model="draft.grossAmount"
                type="number"
                step="0.01"
                min="0"
                inputmode="decimal"
                :disabled="saving"
              />
            </FieldLabel>
            <FieldLabel v-if="draft.rateUnit !== 'fixed_total'" :label="`Brutto gesamt (${draft.currency})`">
              <Input
                v-model="draft.grossTotalAmount"
                type="number"
                step="0.01"
                min="0"
                inputmode="decimal"
                :disabled="saving"
              />
            </FieldLabel>
          </div>
          <FieldLabel
            v-if="snapshot.hasDailyPlatformShare"
            :label="`Plattformanteil pro Tag (${draft.currency})`"
            hint="Leer lassen, um die Standardprovision zu verwenden."
          >
            <Input
              v-model="draft.dailyPlatformShare"
              type="number"
              step="0.01"
              min="0"
              inputmode="decimal"
              :disabled="saving"
            />
          </FieldLabel>
          <Checkbox v-if="snapshot.canEditContract" v-model="draft.requiresContract" :disabled="saving">
            Schriftlicher Vertrag erforderlich
          </Checkbox>
        </section>
        <FieldLabel label="Bedingungen">
          <Textarea v-model="draft.terms" maxlength="12000" rows="4" :disabled="saving" />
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
          <Textarea
            v-model="draft.reason"
            :required="snapshot.hasConfirmedClaim"
            :minlength="snapshot.hasConfirmedClaim ? 5 : undefined"
            maxlength="2000"
            rows="2"
            :disabled="saving"
          />
        </FieldLabel>
      </template>
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
    </form>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="outline" :disabled="saving" @click="close">Abbrechen</Button>
        <Button
          v-if="snapshot && !snapshot.isArchived"
          type="submit"
          form="job-direct-edit-form"
          :disabled="!canSave"
        >
          {{ saving ? 'Wird gespeichert …' : 'Speichern' }}
        </Button>
      </div>
    </template>
  </Dialog>
</template>
