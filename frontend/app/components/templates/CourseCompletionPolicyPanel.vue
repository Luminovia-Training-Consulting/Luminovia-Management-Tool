<script setup lang="ts">
import { useToast } from '#imports'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CompletionPolicyRosterList from '~/components/organisms/CompletionPolicyRosterList.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  loadCompletionPolicy,
  loadRosterWithCompletions,
  pinCompletionPolicyForLearner,
  publishCompletionPolicy,
  revokeCompletionCertificate,
  setCompletionException,
  verifyLearnerCompletion,
  type CompletionPolicyOverview,
  type RosterCompletionEntry,
} from '~/lib/course-completion-policy'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  run: string
  academy?: boolean
  readOnly?: boolean
  disabled?: boolean
}>()

const emit = defineEmits<{ changed: [] }>()
const client = usePortal()
const { session } = usePortalAuth()
const toast = useToast()

const overview = shallowRef<CompletionPolicyOverview | null>(null)
const roster = shallowRef<RosterCompletionEntry[]>([])
const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
const busy = ref(false)
const error = ref('')

const attendancePercent = ref('80')
const assignmentId = ref('')
const competencyId = ref('')
const minimumLevelId = ref('')
const lecturerVerification = ref(false)
const targetAt = ref('')

const actionTarget = shallowRef<{
  kind: 'verify' | 'exception' | 'revoke'
  userId: string
  name: string
  certificateId?: string
  requirement?: 'assignment' | 'competency'
  accepted?: boolean
}>()
const actionReason = ref('')
const expectedDecisionRevision = ref('0')
let controller: AbortController | undefined

function resetController() {
  controller?.abort()
  controller = new AbortController()
  return controller.signal
}
onScopeDispose(() => controller?.abort())

function makeCtx(signal: AbortSignal) {
  if (!client || !session.value) return undefined
  return { client, session: session.value, signal }
}

const assignmentItems = computed<PortalSelectItem[]>(() => [
  selectItem('Keine Pflichtaufgabe', ''),
  ...(overview.value?.assignments ?? []).map((item) => selectItem(item.title, item.id)),
])
const competencyItems = computed<PortalSelectItem[]>(() => [
  selectItem('Keine Pflichtkompetenz', ''),
  ...(overview.value?.framework?.competencies ?? []).map((item) => selectItem(item.title, item.id)),
])
const levelItems = computed<PortalSelectItem[]>(() => [
  selectItem('Bitte wählen', ''),
  ...(overview.value?.framework?.levels ?? []).map((item) => selectItem(item.title, item.id)),
])

function hydrateForm(data: CompletionPolicyOverview) {
  const head = data.head
  attendancePercent.value = String(head?.attendance_percent ?? 80)
  assignmentId.value = head?.assignment_id ?? ''
  competencyId.value = head?.competency_id ?? ''
  minimumLevelId.value = head?.minimum_level_id ?? ''
  lecturerVerification.value = Boolean(head?.lecturer_verification)
  targetAt.value = head?.target_at ? head.target_at.slice(0, 16) : ''
}

async function load() {
  const signal = resetController()
  const ctx = makeCtx(signal)
  if (!ctx) {
    state.value = 'denied'
    return
  }
  state.value = 'loading'
  error.value = ''
  try {
    const [policyData, people] = await Promise.all([
      loadCompletionPolicy(ctx, props.run),
      loadRosterWithCompletions(ctx, props.run).catch(() => []),
    ])
    if (signal.aborted) return
    overview.value = policyData
    roster.value = people
    hydrateForm(policyData)
    state.value = 'ready'
  } catch {
    if (!signal.aborted) {
      error.value = 'Abschlussrichtlinie konnte nicht geladen werden.'
      state.value = 'unavailable'
    }
  }
}

watch([() => props.run, () => session.value?.user.id], () => void load(), { immediate: true })

async function runWrite(action: (signal: AbortSignal) => Promise<void>, title: string) {
  if (busy.value || props.disabled || props.readOnly) return
  const signal = resetController()
  busy.value = true
  error.value = ''
  try {
    await action(signal)
    if (signal.aborted) return
    toast.add({ title, color: 'success' })
    emit('changed')
    await load()
  } catch {
    if (!signal.aborted) {
      error.value = 'Aktion fehlgeschlagen. Bitte Version, Eingaben und Berechtigung prüfen.'
      toast.add({ title: 'Fehler beim Speichern', description: error.value, color: 'error' })
    }
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

function onPublishPolicy() {
  const data = overview.value
  if (!data?.can_manage) return
  const percent = Number(attendancePercent.value)
  if (!Number.isInteger(percent) || percent < 1 || percent > 100) {
    error.value = 'Mindestanwesenheit muss zwischen 1 und 100 % liegen.'
    return
  }
  const hasCompetency = Boolean(competencyId.value)
  if (hasCompetency && !minimumLevelId.value) {
    error.value = 'Bitte ein Mindestniveau für die ausgewählte Kompetenz festlegen.'
    return
  }
  const targetIso = targetAt.value ? new Date(targetAt.value).toISOString() : null
  void runWrite(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    await publishCompletionPolicy(ctx, props.run, data.head?.version ?? 0, {
      attendancePercent: percent,
      assignmentId: assignmentId.value || null,
      competencyPin: hasCompetency ? (data.framework?.pin_version ?? null) : null,
      competencyId: hasCompetency ? competencyId.value : null,
      minimumLevelId: hasCompetency ? minimumLevelId.value : null,
      lecturerVerification: lecturerVerification.value,
      targetAt: targetIso,
    })
  }, 'Abschlussrichtlinie veröffentlicht.')
}

function onPinLearner(member: RosterCompletionEntry) {
  const version = overview.value?.head?.version
  if (!version) return
  void runWrite(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    await pinCompletionPolicyForLearner(ctx, props.run, {
      userId: member.user_id,
      policyVersion: version,
      expectedVersion: 0,
    })
  }, `Richtlinie v${version} für ${member.name} verknüpft.`)
}

function onConfirmAction() {
  const target = actionTarget.value
  const policyVersion = overview.value?.head?.version
  if (!target || actionReason.value.trim().length < 3) return
  if (target.kind === 'revoke' && target.certificateId) {
    const certificateId = target.certificateId
    void runWrite(async (signal) => {
      const ctx = makeCtx(signal)
      if (!ctx) return
      await revokeCompletionCertificate(ctx, {
        runId: props.run,
        academy: Boolean(props.academy),
        certificateId,
        reason: actionReason.value,
      })
      actionTarget.value = undefined
      actionReason.value = ''
    }, 'Bescheinigung widerrufen.')
    return
  }
  if (!policyVersion) return
  const expected = Math.max(0, Number(expectedDecisionRevision.value) || 0)
  void runWrite(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    if (target.kind === 'verify') {
      await verifyLearnerCompletion(ctx, props.run, {
        userId: target.userId,
        policyVersion,
        accepted: target.accepted ?? true,
        reason: actionReason.value,
        expectedVersion: expected,
      })
    } else if (target.kind === 'exception' && target.requirement) {
      await setCompletionException(ctx, props.run, {
        userId: target.userId,
        policyVersion,
        requirement: target.requirement,
        accepted: target.accepted ?? true,
        reason: actionReason.value,
        expectedVersion: expected,
      })
    }
    actionTarget.value = undefined
    actionReason.value = ''
  }, 'Entscheidung gespeichert.')
}
</script>
<template>
  <UCard :class="[portalCardClass({ accent: 'mint' }), 'min-w-0']" :ui="{ body: 'grid gap-4 p-4' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display flex items-center gap-2 font-semibold">
        <UIcon name="i-lucide-shield-check" class="size-4 text-tone" aria-hidden="true" />
        Abschlussrichtlinie &amp; Bescheinigungen
      </h3>
      <UBadge v-if="overview?.head" color="primary" variant="subtle">
        Version {{ overview.head.version }}
      </UBadge>
    </div>
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <AsyncState v-if="state === 'loading' && !overview" state="loading" variant="rows" :count="3" />
    <AsyncState v-else-if="state === 'denied'" state="denied" />
    <AsyncState v-else-if="state === 'unavailable' && !overview" state="unavailable" @retry="load()" />
    <template v-else-if="overview">
      <p v-if="!overview.head" class="text-sm text-muted">Noch keine Abschlussrichtlinie veröffentlicht.</p>
      <form
        v-if="overview.can_manage && !readOnly"
        class="grid gap-3 rounded-xl border border-default bg-elevated p-3"
        @submit.prevent="onPublishPolicy"
      >
        <div class="grid gap-3 sm:grid-cols-2">
          <UFormField label="Mindestanwesenheit (%)">
            <UInput
              v-model="attendancePercent"
              type="number"
              min="1"
              max="100"
              class="w-full"
              :disabled="busy || disabled"
            />
          </UFormField>
          <UFormField label="Zieldatum (optional)">
            <UInput v-model="targetAt" type="datetime-local" class="w-full" :disabled="busy || disabled" />
          </UFormField>
          <UFormField label="Pflichtaufgabe">
            <USelect
              :model-value="toSelectValue(assignmentId)"
              :items="assignmentItems"
              value-key="value"
              label-key="label"
              class="w-full"
              :disabled="busy || disabled"
              @update:model-value="assignmentId = fromSelectValue($event)"
            />
          </UFormField>
          <template v-if="overview.framework?.competencies?.length">
            <UFormField label="Pflichtkompetenz">
              <USelect
                :model-value="toSelectValue(competencyId)"
                :items="competencyItems"
                value-key="value"
                label-key="label"
                class="w-full"
                :disabled="busy || disabled"
                @update:model-value="competencyId = fromSelectValue($event)"
              />
            </UFormField>
            <UFormField v-if="competencyId" label="Mindestniveau">
              <USelect
                :model-value="toSelectValue(minimumLevelId)"
                :items="levelItems"
                value-key="value"
                label-key="label"
                class="w-full"
                :disabled="busy || disabled"
                @update:model-value="minimumLevelId = fromSelectValue($event)"
              />
            </UFormField>
          </template>
        </div>
        <USwitch
          v-model="lecturerVerification"
          label="Dozentenbestätigung erforderlich"
          :disabled="busy || disabled"
        />
        <div class="flex justify-end">
          <UButton type="submit" color="primary" variant="solid" :loading="busy" :disabled="disabled">
            Richtlinie veröffentlichen
          </UButton>
        </div>
      </form>

      <CompletionPolicyRosterList
        :roster="roster"
        :can-manage="overview.can_manage"
        :has-policy="Boolean(overview.head)"
        :requires-verification="Boolean(overview.head?.lecturer_verification)"
        :requires-assignment="Boolean(overview.head?.assignment_id)"
        :read-only="readOnly"
        :busy="busy"
        :disabled="disabled"
        @pin="onPinLearner"
        @action="actionTarget = $event"
      />

      <UModal
        :open="Boolean(actionTarget)"
        :title="
          actionTarget?.kind === 'revoke'
            ? 'Bescheinigung widerrufen'
            : actionTarget?.kind === 'verify'
              ? 'Dozentenbestätigung speichern'
              : 'Ausnahme speichern'
        "
        :description="actionTarget?.name"
        :dismissible="!busy"
        @update:open="!$event && (actionTarget = undefined)"
      >
        <template #body>
          <div class="grid gap-3">
            <UFormField
              v-if="actionTarget && actionTarget.kind !== 'revoke'"
              label="Aktuelle Revisionsnummer"
            >
              <UInput v-model="expectedDecisionRevision" type="number" min="0" class="w-full" />
            </UFormField>
            <UFormField label="Begründung (mind. 3 Zeichen)">
              <UTextarea v-model="actionReason" :rows="3" maxlength="500" class="w-full" />
            </UFormField>
          </div>
        </template>
        <template #footer>
          <div class="flex w-full justify-end gap-2">
            <UButton color="neutral" variant="outline" :disabled="busy" @click="actionTarget = undefined">
              Abbrechen
            </UButton>
            <UButton
              :color="actionTarget?.kind === 'revoke' ? 'error' : 'primary'"
              variant="solid"
              :loading="busy"
              :disabled="actionReason.trim().length < 3"
              @click="onConfirmAction"
            >
              Bestätigen
            </UButton>
          </div>
        </template>
      </UModal>
    </template>
  </UCard>
</template>
