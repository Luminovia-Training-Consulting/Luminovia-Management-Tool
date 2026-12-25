<script setup lang="ts">
import { useToast } from '#imports'
import type { TableColumn } from '@nuxt/ui'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import WeightedPolicyEditor from '~/components/organisms/WeightedPolicyEditor.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { loadRosterWithCompletions, type RosterCompletionEntry } from '~/lib/course-completion-policy'
import {
  readWeightedGradebook,
  releaseWeightedGrade,
  reviewWeightedGrade,
  saveWeightedPolicy,
  setWeightedExemption,
  weightedSourceLabel,
  weightedStatusLabels,
  weightedTreatmentLabels,
  type WeightedGradebookPage,
  type WeightedPolicy,
  type WeightedTreatment,
} from '~/lib/course-gradebook-weighted'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  run: string
  readOnly?: boolean
}>()

const client = usePortal()
const { session } = usePortalAuth()
const toast = useToast()

const page = shallowRef<WeightedGradebookPage | null>(null)
const roster = shallowRef<RosterCompletionEntry[]>([])
const selectedUserId = ref('')
const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
const busy = ref(false)
const error = ref('')
const policyOpen = ref(false)
const reviewReason = ref('')
const exemptTarget = shallowRef<{ key: string; excused: boolean; revision: number }>()
const exemptReason = ref('')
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

const isStaffView = computed(() =>
  Boolean(page.value && (page.value.can_manage || page.value.sources.length)),
)
const learnerItems = computed<PortalSelectItem[]>(() =>
  roster.value.map((member) => selectItem(member.name, member.user_id)),
)

type ComponentRow = {
  key: string
  label: string
  treatment: string
  weight: string
  status: string
  score: string
  exempted: boolean
  exemptionRevision: number
}

const componentColumns: TableColumn<ComponentRow>[] = [
  { accessorKey: 'label', header: 'Leistung' },
  { accessorKey: 'treatment', header: 'Art' },
  { accessorKey: 'weight', header: 'Gewicht' },
  { accessorKey: 'status', header: 'Status' },
  { accessorKey: 'score', header: 'Ergebnis' },
  { id: 'actions', header: '' },
]

const componentRows = computed<ComponentRow[]>(() =>
  (page.value?.preview?.components ?? []).map((item) => {
    const exemption = page.value?.exemptions[item.key]
    return {
      key: item.key,
      label: weightedSourceLabel(item),
      treatment: weightedTreatmentLabels[item.treatment],
      weight: `${item.weight} %`,
      status: weightedStatusLabels[item.status] ?? item.status,
      score: item.score !== null ? `${item.score} %` : '—',
      exempted: Boolean(exemption?.excused),
      exemptionRevision: exemption?.revision ?? 0,
    }
  }),
)

const canReview = computed(() => {
  const data = page.value
  return Boolean(
    !props.readOnly &&
    data?.can_manage &&
    data.policy &&
    selectedUserId.value &&
    data.fingerprint &&
    data.preview?.percent !== null,
  )
})

const canRelease = computed(() => {
  const data = page.value
  if (props.readOnly || !data?.can_manage || !data.policy || !data.review || !selectedUserId.value) {
    return false
  }
  if (data.policy.separate_reviewer && data.review.own_review) return false
  return data.review.policy_version === data.policy.version && data.review.fingerprint === data.fingerprint
})

async function load(userId: string | null = selectedUserId.value || null, before: number | null = null) {
  const signal = resetController()
  const ctx = makeCtx(signal)
  if (!ctx) {
    state.value = 'denied'
    return
  }
  state.value = 'loading'
  error.value = ''
  try {
    const [data, people] = await Promise.all([
      readWeightedGradebook(ctx, props.run, userId, before),
      roster.value.length
        ? Promise.resolve(roster.value)
        : loadRosterWithCompletions(ctx, props.run).catch(() => []),
    ])
    if (signal.aborted) return
    roster.value = people
    page.value = data
    if (data.sources.length && !selectedUserId.value && people.length && userId === null) {
      selectedUserId.value = people[0]!.user_id
      const refreshed = await readWeightedGradebook(ctx, props.run, selectedUserId.value, null)
      if (!signal.aborted) page.value = refreshed
    }
    state.value = 'ready'
  } catch {
    if (!signal.aborted) {
      error.value = 'Gewichtetes Notenbuch konnte nicht geladen werden.'
      state.value = 'unavailable'
    }
  }
}

watch(
  [() => props.run, () => session.value?.user.id],
  () => {
    roster.value = []
    selectedUserId.value = ''
    void load(null, null)
  },
  { immediate: true },
)

async function runWrite(action: (signal: AbortSignal) => Promise<void>, title: string) {
  if (busy.value) return
  const signal = resetController()
  busy.value = true
  error.value = ''
  try {
    await action(signal)
    if (signal.aborted) return
    toast.add({ title, color: 'success' })
  } catch {
    if (!signal.aborted) {
      error.value = 'Speicherung fehlgeschlagen. Bitte Stand aktualisieren und Berechtigung prüfen.'
      toast.add({ title: 'Fehler beim Speichern', description: error.value, color: 'error' })
    }
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

function onSavePolicy(payload: {
  threshold: number
  missing_required: 'block' | 'zero'
  separate_reviewer: boolean
  categories: WeightedPolicy['categories']
  items: Array<{ key: string; weight: number; treatment: WeightedTreatment; category_id: string | null }>
}) {
  const expected = page.value?.policy?.version ?? 0
  void runWrite(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    await saveWeightedPolicy(ctx, props.run, expected, payload)
    policyOpen.value = false
    await load(selectedUserId.value || null, null)
  }, 'Gewichtungsrichtlinie gespeichert.')
}

function onSaveExemption() {
  const target = exemptTarget.value
  const policyVersion = page.value?.policy?.version
  if (!target || !policyVersion || !selectedUserId.value || exemptReason.value.trim().length < 3) return
  void runWrite(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    await setWeightedExemption(ctx, props.run, policyVersion, {
      userId: selectedUserId.value,
      key: target.key,
      excused: target.excused,
      reason: exemptReason.value,
      expectedExemption: target.revision,
    })
    exemptTarget.value = undefined
    exemptReason.value = ''
    await load(selectedUserId.value, null)
  }, 'Ausnahme gespeichert.')
}

function onReview() {
  const data = page.value
  if (!data?.policy || !data.fingerprint || !selectedUserId.value) return
  void runWrite(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    await reviewWeightedGrade(ctx, props.run, data.policy!.version, {
      userId: selectedUserId.value,
      expectedReview: data.review?.revision ?? 0,
      expectedRelease: data.latest_release,
      fingerprint: data.fingerprint!,
      reason: reviewReason.value,
    })
    reviewReason.value = ''
    await load(selectedUserId.value, null)
  }, 'Berechnung geprüft und vorgemerkt.')
}

function onRelease() {
  const data = page.value
  if (!data?.policy || !data.review || !selectedUserId.value) return
  void runWrite(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    await releaseWeightedGrade(ctx, props.run, data.policy!.version, {
      userId: selectedUserId.value,
      expectedReview: data.review!.revision,
      expectedRelease: data.latest_release,
    })
    await load(selectedUserId.value, null)
  }, 'Gewichtete Note freigegeben.')
}
</script>
<template>
  <UCard :class="[portalCardClass({ accent: 'yellow' }), 'min-w-0']" :ui="{ body: 'grid gap-4 p-4' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display flex items-center gap-2 font-semibold">
        <UIcon name="i-lucide-scale" class="size-4 text-tone" aria-hidden="true" />
        Gewichtetes Notenbuch
      </h3>
      <UButton
        v-if="page?.can_manage && !readOnly && page.sources.length"
        size="xs"
        color="neutral"
        variant="outline"
        icon="i-lucide-sliders-horizontal"
        @click="policyOpen = !policyOpen"
      >
        {{ policyOpen ? 'Richtlinie schließen' : 'Richtlinie bearbeiten' }}
      </UButton>
    </div>
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <AsyncState v-if="state === 'loading' && !page" state="loading" variant="rows" :count="3" />
    <AsyncState v-else-if="state === 'denied'" state="denied" />
    <AsyncState v-else-if="state === 'unavailable' && !page" state="unavailable" @retry="load()" />
    <template v-else-if="page">
      <p v-if="page.policy" class="text-xs text-muted">
        Richtlinie v{{ page.policy.version }} · Bestehensgrenze {{ page.policy.threshold }} % ·
        {{ page.policy.separate_reviewer ? 'Vier-Augen-Prinzip aktiv' : 'Direkte Freigabe erlaubt' }}
      </p>
      <p v-else-if="isStaffView" class="text-sm text-muted">Noch keine Gewichtungsrichtlinie hinterlegt.</p>

      <WeightedPolicyEditor
        v-if="policyOpen && page.can_manage && !readOnly"
        :policy="page.policy"
        :sources="page.sources"
        :busy="busy"
        @save="onSavePolicy"
      />

      <UFormField v-if="isStaffView && learnerItems.length" label="Teilnehmende Person">
        <USelect
          :model-value="selectedUserId"
          :items="learnerItems"
          value-key="value"
          label-key="label"
          class="w-full sm:max-w-sm"
          @update:model-value="
            (val) => {
              selectedUserId = fromSelectValue(val)
              exemptTarget = undefined
              void load(selectedUserId || null, null)
            }
          "
        />
      </UFormField>

      <template v-if="page.preview">
        <div class="flex flex-wrap items-center gap-2">
          <UBadge
            :color="page.preview.passed ? 'success' : page.preview.passed === false ? 'error' : 'neutral'"
            variant="subtle"
          >
            {{
              page.preview.percent !== null
                ? `${page.preview.percent} % · ${page.preview.passed ? 'Bestanden' : 'Nicht bestanden'}`
                : 'Nicht vollständig bewertet'
            }}
          </UBadge>
          <UBadge v-if="page.review" color="info" variant="outline">
            Prüfung v{{ page.review.revision }}
          </UBadge>
        </div>
        <UTable :data="componentRows" :columns="componentColumns">
          <template #actions-cell="{ row }">
            <UButton
              v-if="page.can_manage && !readOnly"
              size="xs"
              color="neutral"
              variant="ghost"
              @click="
                exemptTarget = {
                  key: row.original.key,
                  excused: !row.original.exempted,
                  revision: row.original.exemptionRevision,
                }
              "
            >
              {{ row.original.exempted ? 'Befreiung aufheben' : 'Befreien' }}
            </UButton>
          </template>
        </UTable>

        <div v-if="exemptTarget" class="flex flex-wrap items-end gap-2 rounded-xl border border-default p-3">
          <UFormField label="Begründung für Ausnahme (mind. 3 Zeichen)" class="min-w-56 flex-1">
            <UInput v-model="exemptReason" maxlength="500" class="w-full" />
          </UFormField>
          <UButton
            size="sm"
            color="primary"
            :disabled="busy || exemptReason.trim().length < 3"
            @click="onSaveExemption"
          >
            Speichern
          </UButton>
          <UButton size="sm" color="neutral" variant="outline" @click="exemptTarget = undefined"
            >Abbrechen</UButton
          >
        </div>

        <div v-if="page.can_manage && !readOnly" class="flex flex-wrap items-end gap-2">
          <UFormField label="Prüfnotiz (Pflicht bei Neubewertung)" class="min-w-56 flex-1">
            <UInput v-model="reviewReason" maxlength="500" class="w-full" :disabled="busy" />
          </UFormField>
          <UButton color="neutral" variant="outline" :disabled="busy || !canReview" @click="onReview">
            Ergebnis prüfen
          </UButton>
          <UButton color="primary" variant="solid" :disabled="busy || !canRelease" @click="onRelease">
            Note freigeben
          </UButton>
        </div>
        <p v-if="page.policy?.separate_reviewer && page.review?.own_review" class="text-xs text-muted">
          Freigabe erfordert aufgrund des Vier-Augen-Prinzips eine zweite berechtigte Person.
        </p>
      </template>

      <div class="grid gap-2">
        <h4 class="text-sm font-semibold">Freigabeverlauf</h4>
        <AsyncState
          v-if="!page.history.length"
          state="empty"
          message="Noch keine gewichteten Noten freigegeben."
        />
        <div
          v-for="entry in page.history"
          :key="entry.revision"
          class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-default bg-elevated p-3 text-xs"
        >
          <span>Version {{ entry.revision }} · {{ entry.result.percent ?? '—' }} %</span>
          <span class="text-muted">{{ entry.result.passed ? 'Bestanden' : 'Nicht bestanden' }}</span>
        </div>
        <UButton
          v-if="page.next_before"
          size="xs"
          color="neutral"
          variant="outline"
          class="justify-self-start"
          :disabled="busy"
          @click="load(selectedUserId || null, page.next_before)"
        >
          Ältere Freigaben laden
        </UButton>
      </div>
    </template>
  </UCard>
</template>
