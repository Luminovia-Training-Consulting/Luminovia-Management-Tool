<script setup lang="ts">
import { useToast } from '#imports'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  buildDeletionAttempt,
  confirmEntityDeletion,
  deletableKindLabels,
  deletionContactChoices,
  deletionFailure,
  humanizeDeletionDependency,
  invalidateDeletionDomain,
  previewEntityDeletion,
  reassignOrganisationContact,
  resumeEntityDeletion,
  type ContactReplacement,
  type DeletableKind,
  type DeletionAttempt,
  type DeletionContext,
  type DeletionPlan,
  type DeletionReceipt,
} from '~/lib/entity-removal'
import { getNumberFormatter } from '~/lib/format-cache'
import { selectItem } from '~/lib/select-items'
import { abortSignalAny } from '~/lib/abort-signal'

const CLEAR_CONTACT_SENTINEL = '__clear__'

const props = defineProps<{
  open: boolean
  ctx: DeletionContext
  kind: DeletableKind
  targetId: string
  targetLabel: string
  canSkip?: boolean
}>()
const emit = defineEmits<{
  'update:open': [value: boolean]
  deleted: [receipt: DeletionReceipt]
  skip: []
}>()

const toast = useToast()

const titles: Record<DeletableKind, string> = {
  account: 'Account endgültig löschen',
  announcement: 'Ankündigung endgültig löschen',
  assignment: 'Einsatz endgültig löschen',
  availability: 'Verfügbarkeit endgültig löschen',
  building_block: 'Baustein endgültig löschen',
  chat_room: 'Chatraum endgültig löschen',
  contract: 'Vertrag endgültig löschen',
  course_review: 'Kursbewertung endgültig löschen',
  course_run: 'Durchführung endgültig löschen',
  course_session: 'Unterrichtstermin endgültig löschen',
  course_template: 'Kursvorlage endgültig löschen',
  document: 'Dokument endgültig löschen',
  forum_post: 'Forenbeitrag endgültig löschen',
  forum_thread: 'Forendiskussion endgültig löschen',
  global_event: 'Globalen Termin endgültig löschen',
  invoice: 'Rechnung endgültig löschen',
  job: 'Auftrag endgültig löschen',
  message: 'Nachricht endgültig löschen',
  organisation: 'Unternehmen endgültig löschen',
  organisation_contact: 'Ansprechperson endgültig löschen',
  personal_event: 'Persönlichen Termin endgültig löschen',
  resource_comment: 'Kommentar endgültig löschen',
  saved_job_view: 'Gespeicherte Ansicht endgültig löschen',
  topic: 'Thema endgültig löschen',
  wiki_page: 'Wikiseite endgültig löschen',
}
const failureMessages = {
  session: 'Deine Sitzung hat sich geändert. Bitte melde dich erneut an.',
  denied: 'Du hast keine Berechtigung für diese endgültige Löschung.',
  changed: 'Die Löschvorschau ist abgelaufen oder der Datensatz wurde geändert. Bitte prüfe erneut.',
  unavailable: 'Der Löschdienst ist derzeit nicht erreichbar. Bitte versuche es erneut.',
} as const
const countFormatter = getNumberFormatter('de', {})

const plan = shallowRef<DeletionPlan>()
const attempt = shallowRef<DeletionAttempt>()
const receipt = shallowRef<DeletionReceipt>()
const failure = ref<keyof typeof failureMessages>()
const error = ref('')
const loading = ref(false)
const busy = ref(false)
const acknowledged = ref(false)
const confirmation = ref('')

const replacementChoices = shallowRef<ContactReplacement[]>([])
const selectedReplacement = ref('')
const choiceSearch = ref('')
const choiceCursor = ref<string | null>(null)
const choicesLoading = ref(false)
const reassignBusy = ref(false)
const reassignNotice = ref('')
const reassignError = ref('')

let controller: AbortController | undefined
function abortActive() {
  controller?.abort()
  controller = undefined
}
onScopeDispose(abortActive)

const countEntries = computed(() => Object.entries(plan.value?.counts ?? {}))
const isBlocked = computed(() =>
  Boolean(plan.value && (!plan.value.can_confirm || plan.value.blockers.length > 0)),
)
const contactReassignment = computed(() => {
  if (props.kind !== 'organisation_contact') return undefined
  const info = plan.value?.contact_reassignment
  if (!info || info.course_count + info.company_default_count === 0) return undefined
  return info
})
const replacementItems = computed(() => [
  selectItem('Verknüpfungen entfernen (kein Ersatzkontakt)', CLEAR_CONTACT_SENTINEL),
  ...replacementChoices.value.map((item) => selectItem(item.name || item.id, item.id)),
])
const canApplyReassignment = computed(
  () =>
    Boolean(contactReassignment.value) &&
    Boolean(selectedReplacement.value) &&
    !reassignBusy.value &&
    !busy.value &&
    !loading.value,
)
const hasPendingReceipt = computed(() => Boolean(receipt.value && receipt.value.status !== 'completed'))
const canConfirm = computed(
  () =>
    Boolean(plan.value) &&
    !isBlocked.value &&
    !hasPendingReceipt.value &&
    !busy.value &&
    !reassignBusy.value &&
    !loading.value &&
    acknowledged.value &&
    confirmation.value.trim() === 'DELETE',
)

function resetReassignmentState() {
  replacementChoices.value = []
  selectedReplacement.value = ''
  choiceSearch.value = ''
  choiceCursor.value = null
  choicesLoading.value = false
  reassignBusy.value = false
  reassignNotice.value = ''
  reassignError.value = ''
}

function resetState(preserveNotice = false) {
  const keptNotice = preserveNotice ? reassignNotice.value : ''
  plan.value = undefined
  attempt.value = undefined
  receipt.value = undefined
  failure.value = undefined
  error.value = ''
  loading.value = false
  busy.value = false
  acknowledged.value = false
  confirmation.value = ''
  resetReassignmentState()
  if (keptNotice) reassignNotice.value = keptNotice
}

function seedReassignmentFromPlan(next: DeletionPlan) {
  const info = next.contact_reassignment
  if (
    props.kind !== 'organisation_contact' ||
    !info ||
    info.course_count + info.company_default_count === 0
  ) {
    return
  }
  replacementChoices.value = [...info.replacements]
  choiceCursor.value = info.has_more ? (info.replacements.at(-1)?.id ?? null) : null
  selectedReplacement.value = info.replacements[0]?.id ?? CLEAR_CONTACT_SENTINEL
}

async function loadPreview(preserveNotice = false) {
  if (!props.open || !props.targetId) return
  abortActive()
  resetState(preserveNotice)
  const ctrl = new AbortController()
  controller = ctrl
  const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
  loading.value = true
  try {
    const next = await previewEntityDeletion({ ...props.ctx, signal }, props.kind, props.targetId)
    if (!signal.aborted) {
      plan.value = next
      seedReassignmentFromPlan(next)
    }
  } catch (cause) {
    if (!signal.aborted) failure.value = deletionFailure(cause)
  } finally {
    if (controller === ctrl) controller = undefined
    if (!signal.aborted) loading.value = false
  }
}

async function loadChoices(append = false) {
  const currentPlan = plan.value
  if (!currentPlan || !contactReassignment.value || choicesLoading.value || reassignBusy.value) return
  const afterId = append ? choiceCursor.value : null
  if (append && !afterId) return
  choicesLoading.value = true
  reassignError.value = ''
  try {
    const page = await deletionContactChoices(props.ctx, currentPlan.plan_id, {
      search: choiceSearch.value,
      afterId,
    })
    if (props.ctx.signal.aborted || plan.value?.plan_id !== currentPlan.plan_id) return
    if (append) {
      const seen = new Set(replacementChoices.value.map((item) => item.id))
      replacementChoices.value = [
        ...replacementChoices.value,
        ...page.items.filter((item) => !seen.has(item.id)),
      ]
    } else {
      replacementChoices.value = page.items
      if (
        selectedReplacement.value !== CLEAR_CONTACT_SENTINEL &&
        !page.items.some((item) => item.id === selectedReplacement.value)
      ) {
        selectedReplacement.value = page.items[0]?.id ?? CLEAR_CONTACT_SENTINEL
      }
    }
    choiceCursor.value = page.next_cursor
  } catch (cause) {
    if (!props.ctx.signal.aborted) {
      reassignError.value = failureMessages[deletionFailure(cause)]
    }
  } finally {
    if (!props.ctx.signal.aborted) choicesLoading.value = false
  }
}

async function applyReassignment() {
  const currentPlan = plan.value
  if (!currentPlan || !canApplyReassignment.value) return
  const replacementId =
    selectedReplacement.value === CLEAR_CONTACT_SENTINEL ? null : selectedReplacement.value
  abortActive()
  const ctrl = new AbortController()
  controller = ctrl
  const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
  reassignBusy.value = true
  reassignError.value = ''
  reassignNotice.value = ''
  error.value = ''
  try {
    const result = await reassignOrganisationContact(
      { ...props.ctx, signal },
      currentPlan.plan_id,
      replacementId,
    )
    if (signal.aborted) return
    const total = result.course_count + result.company_default_count
    const message = replacementId
      ? `${countFormatter.format(total)} Verknüpfung(en) auf die gewählte Ansprechperson übertragen. Vorschau wird aktualisiert.`
      : `${countFormatter.format(total)} Verknüpfung(en) entfernt. Vorschau wird aktualisiert.`
    reassignNotice.value = message
    toast.add({
      title: replacementId ? 'Verknüpfungen übertragen' : 'Verknüpfungen entfernt',
      description: message,
      color: 'success',
    })
    invalidateDeletionDomain('organisation_contact')
    reassignBusy.value = false
    await loadPreview(true)
  } catch (cause) {
    if (!signal.aborted) {
      const message = failureMessages[deletionFailure(cause)]
      reassignError.value = message
      toast.add({ title: 'Übertragung fehlgeschlagen', description: message, color: 'error' })
    }
  } finally {
    if (controller === ctrl) controller = undefined
    if (!signal.aborted) reassignBusy.value = false
  }
}

watch(
  [() => props.open, () => props.kind, () => props.targetId],
  () => {
    abortActive()
    resetState()
    if (props.open && props.targetId) void loadPreview()
  },
  { immediate: true },
)

function close() {
  if (!busy.value && !reassignBusy.value) emit('update:open', false)
}

function onDialogOpen(value: boolean) {
  if (!value) close()
}

function handleReceipt(result: DeletionReceipt) {
  receipt.value = result
  if (result.status === 'completed') {
    invalidateDeletionDomain(props.kind)
    toast.add({
      title: `${deletableKindLabels[props.kind]} gelöscht`,
      description: plan.value?.label || props.targetLabel,
      color: 'success',
    })
    emit('deleted', result)
    emit('update:open', false)
  }
}

async function execute(action: (signal: AbortSignal) => Promise<void>) {
  abortActive()
  const ctrl = new AbortController()
  controller = ctrl
  const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
  busy.value = true
  error.value = ''
  try {
    await action(signal)
  } catch (cause) {
    if (!signal.aborted) {
      const message = failureMessages[deletionFailure(cause)]
      error.value = message
      toast.add({ title: 'Löschung fehlgeschlagen', description: message, color: 'error' })
    }
  } finally {
    if (controller === ctrl) controller = undefined
    if (!signal.aborted) busy.value = false
  }
}

async function confirm() {
  const currentPlan = plan.value
  if (
    !currentPlan ||
    busy.value ||
    reassignBusy.value ||
    loading.value ||
    isBlocked.value ||
    hasPendingReceipt.value
  ) {
    return
  }
  let currentAttempt = attempt.value
  if (!currentAttempt) {
    try {
      currentAttempt = buildDeletionAttempt(
        currentPlan,
        props.targetId,
        acknowledged.value,
        confirmation.value,
      )
      attempt.value = currentAttempt
    } catch (cause) {
      error.value = failureMessages[deletionFailure(cause)]
      return
    }
  }
  await execute(async (signal) => {
    const result = await confirmEntityDeletion({ ...props.ctx, signal }, props.kind, currentAttempt)
    if (!signal.aborted) handleReceipt(result)
  })
}

async function resume() {
  const currentReceipt = receipt.value
  if (!currentReceipt || currentReceipt.status === 'completed' || busy.value || reassignBusy.value) return
  await execute(async (signal) => {
    const result = await resumeEntityDeletion({ ...props.ctx, signal }, props.kind, currentReceipt)
    if (!signal.aborted) handleReceipt(result)
  })
}
</script>

<template>
  <UModal
    :open="props.open"
    :title="titles[props.kind]"
    :description="props.targetLabel"
    :dismissible="!busy && !reassignBusy"
    @update:open="onDialogOpen"
  >
    <template #body>
      <div class="grid min-w-0 gap-4 text-sm">
        <UAlert
          v-if="reassignNotice"
          color="success"
          variant="subtle"
          role="status"
          :description="reassignNotice"
        />
        <AsyncState v-if="loading" state="loading" />
        <template v-else-if="failure">
          <AsyncState v-if="failure === 'unavailable'" state="unavailable" @retry="loadPreview()" />
          <AsyncState v-else-if="failure === 'denied'" state="denied" :message="failureMessages.denied" />
          <div v-else class="grid gap-3">
            <UAlert color="error" variant="subtle" role="alert" :description="failureMessages[failure]" />
            <UButton
              v-if="failure === 'changed'"
              color="neutral"
              variant="outline"
              class="justify-self-start"
              @click="loadPreview()"
            >
              Neu prüfen
            </UButton>
          </div>
        </template>
        <template v-else-if="plan">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p class="min-w-0 font-semibold wrap-anywhere">{{ plan.label || props.targetLabel }}</p>
            <UBadge color="neutral" variant="outline" :title="props.kind">
              {{ deletableKindLabels[props.kind] }}
            </UBadge>
          </div>

          <UAlert
            color="error"
            variant="subtle"
            role="alert"
            icon="i-lucide-triangle-alert"
            description="Diese Aktion entfernt alle verknüpften Daten dauerhaft aus der Datenbank und kann nicht rückgängig gemacht werden."
          />

          <div v-if="countEntries.length" class="grid gap-2">
            <p class="text-xs font-medium text-muted">Betroffene Einträge</p>
            <dl class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/40 p-3">
              <div
                v-for="[table, count] in countEntries"
                :key="table"
                class="flex items-center justify-between gap-3"
              >
                <dt class="min-w-0 wrap-anywhere text-muted" :title="table">
                  {{ humanizeDeletionDependency(table) }}
                </dt>
                <dd class="shrink-0 font-medium tabular-nums">{{ countFormatter.format(count) }}</dd>
              </div>
            </dl>
          </div>

          <section
            v-if="contactReassignment"
            class="grid gap-3 rounded-lg border border-warning/40 bg-surface-muted/35 p-3"
            aria-label="Aktive Kontaktzuordnungen neu zuweisen"
          >
            <div class="space-y-1">
              <p class="font-medium">Aktive Verknüpfungen vor der Löschung umhängen</p>
              <p class="text-xs text-muted">
                {{ countFormatter.format(contactReassignment.course_count) }} Kurszuordnung(en) und
                {{ countFormatter.format(contactReassignment.company_default_count) }}
                Versand-/Standardkontakt-Einstellung(en) verweisen auf diese Ansprechperson. Übertrage sie auf
                einen Ersatzkontakt desselben Unternehmens oder entferne die Verknüpfungen.
              </p>
            </div>
            <div
              v-if="contactReassignment.has_more || choiceSearch || choiceCursor"
              class="flex flex-wrap items-center gap-2"
            >
              <UInput
                v-model="choiceSearch"
                placeholder="Ersatzkontakt suchen"
                aria-label="Ersatzkontakt suchen"
                class="min-w-0 flex-1"
                :disabled="choicesLoading || reassignBusy"
                @keydown.enter.prevent="loadChoices(false)"
              />
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                :disabled="choicesLoading || reassignBusy"
                @click="loadChoices(false)"
              >
                Suchen
              </UButton>
              <UButton
                v-if="choiceCursor"
                color="neutral"
                variant="ghost"
                size="sm"
                :disabled="choicesLoading || reassignBusy"
                @click="loadChoices(true)"
              >
                Weitere laden
              </UButton>
            </div>
            <label class="grid gap-1 text-xs font-medium text-muted">
              Ersatzkontakt oder Verknüpfung entfernen
              <USelect
                v-model="selectedReplacement"
                :items="replacementItems"
                value-key="value"
                label-key="label"
                aria-label="Ersatzkontakt auswählen"
                class="w-full"
                :disabled="reassignBusy || choicesLoading || busy"
              />
            </label>
            <UAlert
              v-if="reassignError"
              color="error"
              variant="subtle"
              role="alert"
              :description="reassignError"
            />
            <div class="flex flex-wrap gap-2">
              <UButton
                color="primary"
                variant="solid"
                size="sm"
                :loading="reassignBusy"
                :disabled="!canApplyReassignment"
                @click="applyReassignment"
              >
                {{
                  selectedReplacement === CLEAR_CONTACT_SENTINEL
                    ? 'Verknüpfungen entfernen'
                    : 'Verknüpfungen übertragen'
                }}
              </UButton>
            </div>
          </section>

          <UAlert
            v-if="isBlocked"
            color="warning"
            variant="subtle"
            role="status"
            title="Die endgültige Löschung ist derzeit blockiert."
          >
            <template #description>
              <p>Bitte entferne oder bereinige zuerst die folgenden Verknüpfungen:</p>
              <ul v-if="plan.blockers.length" class="mt-2 grid gap-1">
                <li
                  v-for="(blocker, index) in plan.blockers"
                  :key="blocker.kind + '-' + index"
                  class="flex items-center justify-between gap-3"
                >
                  <span class="min-w-0 wrap-anywhere" :title="blocker.kind">{{
                    humanizeDeletionDependency(blocker.kind)
                  }}</span>
                  <span class="shrink-0 font-medium tabular-nums">{{
                    countFormatter.format(blocker.count)
                  }}</span>
                </li>
              </ul>
            </template>
          </UAlert>

          <UAlert
            v-else-if="hasPendingReceipt && receipt"
            color="warning"
            variant="subtle"
            role="status"
            :title="
              receipt.status === 'failed'
                ? 'Der Löschvorgang wurde unterbrochen.'
                : 'Der Löschvorgang wird noch verarbeitet.'
            "
            description="Setze den begonnenen Vorgang fort, um die Löschung abzuschließen."
          />

          <div v-else class="grid gap-3">
            <UCheckbox
              v-model="acknowledged"
              :disabled="busy || reassignBusy"
              label="Ich verstehe, dass diese Löschung unwiderruflich ist."
            />
            <div class="grid gap-1.5">
              <p class="text-xs text-muted">Zur Bestätigung DELETE eingeben</p>
              <UInput
                v-model="confirmation"
                placeholder="DELETE"
                aria-label="Zur Bestätigung DELETE eingeben"
                autocomplete="off"
                autocapitalize="off"
                :spellcheck="false"
                :disabled="busy || reassignBusy"
                class="w-full"
              />
            </div>
          </div>

          <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
        </template>
      </div>
    </template>

    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="busy || reassignBusy" @click="close">
          Abbrechen
        </UButton>
        <UButton
          v-if="props.canSkip && (isBlocked || failure || error)"
          color="neutral"
          variant="outline"
          :disabled="busy || reassignBusy"
          @click="emit('skip')"
        >
          Überspringen
        </UButton>
        <UButton
          v-if="plan && !isBlocked && hasPendingReceipt"
          color="error"
          variant="solid"
          :disabled="busy || reassignBusy"
          @click="resume"
        >
          Löschvorgang fortsetzen
        </UButton>
        <UButton
          v-else-if="plan && !isBlocked"
          color="error"
          variant="solid"
          :disabled="!canConfirm"
          @click="confirm"
        >
          Endgültig löschen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
