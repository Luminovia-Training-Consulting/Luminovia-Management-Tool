<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { Percent, RefreshCw, Save } from 'lucide-vue-next'
import type { AdminContext } from '~/lib/admin'
import {
  formatPercentDe,
  formatPercentInput,
  governanceErrorMessage,
  governanceFailure,
  readCompensationPolicy,
  saveCompensationPolicy,
  validateCompensationDraft,
  type CompensationPolicy,
  type GovernanceFailure,
} from '~/lib/platform-governance'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Label from '~/components/ui/Label.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

const props = withDefaults(defineProps<{ ctx: AdminContext; writable?: boolean }>(), {
  writable: true,
})

const policy = shallowRef<CompensationPolicy>()
const loadError = ref<'denied' | 'unavailable'>()
const regularDraft = ref('')
const seniorDraft = ref('')
const loading = ref(false)
const saving = ref(false)
const feedback = shallowRef<{
  tone: 'success' | 'warning' | 'destructive'
  text: string
  stale?: boolean
} | null>(null)

let controller: AbortController | undefined
onBeforeUnmount(() => controller?.abort())

const validation = computed(() => validateCompensationDraft(regularDraft.value, seniorDraft.value))

const currentVersion = computed(() => policy.value?.policy_version ?? 0)

const savedRegularCents = computed(() => {
  const value = policy.value?.regular_lecturer_percent
  return value === null || value === undefined ? null : Math.round(value * 100)
})

const savedSeniorCents = computed(() => {
  const value = policy.value?.senior_lecturer_percent
  return value === null || value === undefined ? null : Math.round(value * 100)
})

const hasChanges = computed(() => {
  if (!policy.value?.can_manage_gross) return false
  if (!validation.value.ok) return true
  if (!policy.value.policy_configured) return true
  return (
    validation.value.regularCents !== savedRegularCents.value ||
    validation.value.seniorCents !== savedSeniorCents.value
  )
})

const canSave = computed(
  () =>
    props.writable &&
    !loading.value &&
    !saving.value &&
    policy.value?.can_manage_gross === true &&
    validation.value.ok &&
    hasChanges.value,
)

function syncDraft(next: CompensationPolicy) {
  regularDraft.value = formatPercentInput(next.regular_lecturer_percent)
  seniorDraft.value = formatPercentInput(next.senior_lecturer_percent)
}

function resetDraft() {
  if (!policy.value) return
  syncDraft(policy.value)
  feedback.value = null
}

async function load() {
  if (loading.value || saving.value || props.ctx.signal.aborted) return
  controller?.abort()
  const current = new AbortController()
  controller = current
  loading.value = true
  loadError.value = undefined
  feedback.value = null
  try {
    const result = await readCompensationPolicy(props.ctx, current.signal)
    if (current.signal.aborted || props.ctx.signal.aborted) return
    policy.value = result
    syncDraft(result)
  } catch (cause) {
    if (current.signal.aborted || props.ctx.signal.aborted) return
    const kind: GovernanceFailure = governanceFailure(cause)
    loadError.value = kind === 'denied' ? 'denied' : 'unavailable'
  } finally {
    if (!current.signal.aborted && !props.ctx.signal.aborted) loading.value = false
  }
}

async function save() {
  if (!canSave.value || !policy.value || !validation.value.ok || props.ctx.signal.aborted) return
  controller?.abort()
  const current = new AbortController()
  controller = current
  saving.value = true
  feedback.value = null
  try {
    const updated = await saveCompensationPolicy(
      props.ctx,
      {
        regularPercent: validation.value.regular,
        seniorPercent: validation.value.senior,
        expectedVersion: currentVersion.value,
      },
      current.signal,
    )
    if (current.signal.aborted || props.ctx.signal.aborted) return
    policy.value = updated
    syncDraft(updated)
    feedback.value = {
      tone: 'success',
      text: `Vergütungsstandards gespeichert (Version ${updated.policy_version ?? currentVersion.value + 1}).`,
    }
  } catch (cause) {
    if (current.signal.aborted || props.ctx.signal.aborted) return
    const kind = governanceFailure(cause)
    if (kind === 'denied') {
      policy.value = undefined
      loadError.value = 'denied'
      return
    }
    feedback.value = {
      tone: 'destructive',
      text: governanceErrorMessage(kind, 'compensation'),
      stale: kind === 'conflict',
    }
  } finally {
    if (!current.signal.aborted && !props.ctx.signal.aborted) saving.value = false
  }
}

onMounted(() => {
  void load()
})
</script>

<template>
  <Card accent="yellow" class="grid min-w-0 gap-4 rounded-2xl p-5">
    <header class="flex min-w-0 flex-wrap items-start justify-between gap-3">
      <div class="flex min-w-0 items-start gap-3">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
          <Percent class="size-5" aria-hidden="true" />
        </span>
        <div class="grid min-w-0 gap-0.5">
          <h3 class="font-display text-lg leading-tight font-semibold tracking-tight wrap-anywhere">
            Vergütungsstandards
          </h3>
          <p class="text-sm text-muted-foreground wrap-anywhere">
            Standardanteile für neue und noch unbesetzte Angebote. Bereits angenommene Verträge bleiben
            unverändert.
          </p>
        </div>
      </div>
      <div v-if="policy?.can_manage_gross" class="flex flex-wrap items-center gap-2">
        <Badge :variant="policy.policy_configured ? 'success' : 'warning'">
          {{ policy.policy_configured ? 'Konfiguriert' : 'Nicht konfiguriert' }}
        </Badge>
        <Badge variant="neutral" class="tabular-nums">Version {{ currentVersion }}</Badge>
      </div>
    </header>

    <AsyncState v-if="loadError" :state="loadError" @retry="load" />
    <AsyncState v-else-if="!policy" state="loading" />
    <Alert v-else-if="!policy.can_manage_gross" tone="info">
      Keine Berechtigung zum Einsehen oder Bearbeiten der globalen Vergütungsstandards.
    </Alert>
    <template v-else>
      <div class="grid gap-3 sm:grid-cols-2">
        <div class="grid gap-0.5 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3">
          <span class="text-xs font-medium text-muted-foreground">Standard-Dozierende (aktuell)</span>
          <strong class="font-display text-lg font-semibold tabular-nums">
            {{ formatPercentDe(policy.regular_lecturer_percent) }}
          </strong>
          <span
            v-if="policy.regular_lecturer_percent !== null && policy.regular_lecturer_percent !== undefined"
            class="text-xs text-muted-foreground tabular-nums"
          >
            Plattformanteil: {{ formatPercentDe(100 - policy.regular_lecturer_percent) }}
          </span>
        </div>
        <div class="grid gap-0.5 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3">
          <span class="text-xs font-medium text-muted-foreground">Senior-Dozierende (aktuell)</span>
          <strong class="font-display text-lg font-semibold tabular-nums">
            {{ formatPercentDe(policy.senior_lecturer_percent) }}
          </strong>
          <span
            v-if="policy.senior_lecturer_percent !== null && policy.senior_lecturer_percent !== undefined"
            class="text-xs text-muted-foreground tabular-nums"
          >
            Plattformanteil: {{ formatPercentDe(100 - policy.senior_lecturer_percent) }}
          </span>
        </div>
      </div>

      <Alert v-if="feedback" :tone="feedback.tone">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span>{{ feedback.text }}</span>
          <Button v-if="feedback.stale" size="sm" variant="outline" shape="pill" @click="load">
            <RefreshCw class="size-3.5" aria-hidden="true" />
            Neu laden
          </Button>
        </div>
      </Alert>

      <form class="grid gap-4" novalidate @submit.prevent="save">
        <div class="grid gap-3 sm:grid-cols-2">
          <div class="grid gap-1.5">
            <Label for="platform-regular-percent">Standard-Dozierende (%)</Label>
            <Input
              id="platform-regular-percent"
              v-model="regularDraft"
              type="text"
              inputmode="decimal"
              autocomplete="off"
              placeholder="z. B. 50"
              class="tabular-nums"
              :disabled="!writable || loading || saving"
            />
          </div>
          <div class="grid gap-1.5">
            <Label for="platform-senior-percent">Senior-Dozierende (%)</Label>
            <Input
              id="platform-senior-percent"
              v-model="seniorDraft"
              type="text"
              inputmode="decimal"
              autocomplete="off"
              placeholder="z. B. 65"
              class="tabular-nums"
              :disabled="!writable || loading || saving"
            />
          </div>
        </div>

        <Alert
          v-if="!validation.ok && (regularDraft.trim() || seniorDraft.trim())"
          tone="warning"
          role="alert"
        >
          {{ validation.message }}
        </Alert>
        <p v-else-if="validation.ok" class="text-xs text-muted-foreground tabular-nums">
          Plattformanteil bei Speicherung: Standard {{ formatPercentDe(100 - validation.regular) }} · Senior
          {{ formatPercentDe(100 - validation.senior) }}
        </p>

        <div class="flex flex-wrap items-center gap-2">
          <Button type="submit" shape="pill" :disabled="!canSave">
            <Save class="size-4" aria-hidden="true" />
            {{ saving ? 'Speichert…' : 'Speichern' }}
          </Button>
          <Button
            type="button"
            variant="outline"
            shape="pill"
            :disabled="loading || saving || !hasChanges"
            @click="resetDraft"
          >
            Zurücksetzen
          </Button>
          <Button type="button" variant="ghost" shape="pill" :disabled="loading || saving" @click="load">
            <RefreshCw class="size-4" aria-hidden="true" />
            Neu laden
          </Button>
        </div>
      </form>
    </template>
  </Card>
</template>
