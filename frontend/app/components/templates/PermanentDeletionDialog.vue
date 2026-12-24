<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  buildDeletionAttempt,
  confirmEntityDeletion,
  deletableKindLabels,
  deletionFailure,
  humanizeDeletionDependency,
  previewEntityDeletion,
  resumeEntityDeletion,
  type DeletableKind,
  type DeletionAttempt,
  type DeletionContext,
  type DeletionPlan,
  type DeletionReceipt,
} from '~/lib/entity-removal'
import { getNumberFormatter } from '~/lib/format-cache'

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
const hasPendingReceipt = computed(() => Boolean(receipt.value && receipt.value.status !== 'completed'))
const canConfirm = computed(
  () =>
    Boolean(plan.value) &&
    !isBlocked.value &&
    !hasPendingReceipt.value &&
    !busy.value &&
    !loading.value &&
    acknowledged.value &&
    confirmation.value.trim() === 'DELETE',
)

function resetState() {
  plan.value = undefined
  attempt.value = undefined
  receipt.value = undefined
  failure.value = undefined
  error.value = ''
  loading.value = false
  busy.value = false
  acknowledged.value = false
  confirmation.value = ''
}

async function loadPreview() {
  if (!props.open || !props.targetId) return
  abortActive()
  resetState()
  const ctrl = new AbortController()
  controller = ctrl
  const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
  loading.value = true
  try {
    const next = await previewEntityDeletion({ ...props.ctx, signal }, props.kind, props.targetId)
    if (!signal.aborted) plan.value = next
  } catch (cause) {
    if (!signal.aborted) failure.value = deletionFailure(cause)
  } finally {
    if (controller === ctrl) controller = undefined
    if (!signal.aborted) loading.value = false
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
  if (!busy.value) emit('update:open', false)
}

function onDialogOpen(value: boolean) {
  if (!value) close()
}

function handleReceipt(result: DeletionReceipt) {
  receipt.value = result
  if (result.status === 'completed') {
    emit('deleted', result)
    emit('update:open', false)
  }
}

async function execute(action: (signal: AbortSignal) => Promise<void>) {
  abortActive()
  const ctrl = new AbortController()
  controller = ctrl
  const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
  busy.value = true
  error.value = ''
  try {
    await action(signal)
  } catch (cause) {
    if (!signal.aborted) error.value = failureMessages[deletionFailure(cause)]
  } finally {
    if (controller === ctrl) controller = undefined
    if (!signal.aborted) busy.value = false
  }
}

async function confirm() {
  const currentPlan = plan.value
  if (!currentPlan || busy.value || loading.value || isBlocked.value || hasPendingReceipt.value) return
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
  if (!currentReceipt || currentReceipt.status === 'completed' || busy.value) return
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
    :dismissible="!busy"
    @update:open="onDialogOpen"
  >
    <template #body>
      <div class="grid min-w-0 gap-4 text-sm">
        <AsyncState v-if="loading" state="loading" />
        <template v-else-if="failure">
          <AsyncState v-if="failure === 'unavailable'" state="unavailable" @retry="loadPreview" />
          <AsyncState v-else-if="failure === 'denied'" state="denied" :message="failureMessages.denied" />
          <div v-else class="grid gap-3">
            <UAlert color="error" variant="subtle" role="alert" :description="failureMessages[failure]" />
            <UButton
              v-if="failure === 'changed'"
              color="neutral"
              variant="outline"
              class="justify-self-start"
              @click="loadPreview"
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
            <p class="text-xs font-medium text-muted-foreground">Betroffene Einträge</p>
            <dl class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/40 p-3">
              <div
                v-for="[table, count] in countEntries"
                :key="table"
                class="flex items-center justify-between gap-3"
              >
                <dt class="min-w-0 wrap-anywhere text-muted-foreground" :title="table">
                  {{ humanizeDeletionDependency(table) }}
                </dt>
                <dd class="shrink-0 font-medium tabular-nums">{{ countFormatter.format(count) }}</dd>
              </div>
            </dl>
          </div>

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
              :disabled="busy"
              label="Ich verstehe, dass diese Löschung unwiderruflich ist."
            />
            <div class="grid gap-1.5">
              <p class="text-xs text-muted-foreground">Zur Bestätigung DELETE eingeben</p>
              <UInput
                v-model="confirmation"
                placeholder="DELETE"
                aria-label="Zur Bestätigung DELETE eingeben"
                autocomplete="off"
                autocapitalize="off"
                :spellcheck="false"
                :disabled="busy"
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
        <UButton color="neutral" variant="outline" :disabled="busy" @click="close">Abbrechen</UButton>
        <UButton
          v-if="props.canSkip && (isBlocked || failure || error)"
          color="neutral"
          variant="outline"
          :disabled="busy"
          @click="emit('skip')"
        >
          Überspringen
        </UButton>
        <UButton
          v-if="plan && !isBlocked && hasPendingReceipt"
          color="error"
          variant="solid"
          :disabled="busy"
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
