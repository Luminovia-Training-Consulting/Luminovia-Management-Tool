<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { commandFailure } from '~/lib/review-command'
import {
  normalizedPlan,
  initialPlan,
  readOffer,
  reviewOffer,
  confirmOffer,
  rateNames,
  type TrainingPlan,
  type ReviewedOffer,
} from '~/lib/training-price'
import TrainingPresets from './TrainingPresets.vue'
import TrainingBreakdown from '~/components/organisms/TrainingBreakdown.vue'
import TrainingPlanForm from '~/components/organisms/TrainingPlanForm.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ jobId: string }>()
const emit = defineEmits<{ saved: [] }>()
const { permissions } = usePortalAuth()
const allowed = computed(() => permissions.value.includes('finance.gross.read'))
const open = ref(false)
const { request, online } = useScopedRpc(() => open.value && allowed.value)
const { value: offer, state, reload } = useScopedRead(request, () => props.jobId, readOffer)
const draft = shallowRef<TrainingPlan>()
const review = shallowRef<ReviewedOffer>()
const action = ref<'preview' | 'save'>()
const savingPreset = ref(false)
const busy = computed(() => !!action.value || savingPreset.value)
const locked = ref(false),
  error = ref(''),
  saved = ref(false)
watch(
  () => props.jobId,
  () => {
    open.value = false
  },
  { flush: 'sync' },
)
watch(
  offer,
  (row) => {
    draft.value = row ? initialPlan(row) : undefined
    review.value = undefined
    error.value = ''
    locked.value = savingPreset.value = saved.value = false
    action.value = undefined
  },
  { flush: 'sync' },
)
watch(
  draft,
  () => {
    review.value = undefined
    saved.value = false
    if (!locked.value) error.value = ''
  },
  { flush: 'sync' },
)
async function run(kind: 'preview' | 'save') {
  const client = request.value,
    base = offer.value,
    plan = draft.value,
    previous = review.value
  if (!client || !base?.editable || !plan || busy.value || locked.value || (kind === 'save' && !previous))
    return
  saved.value = false
  error.value = ''
  try {
    normalizedPlan(base, plan)
  } catch (err) {
    error.value =
      err instanceof Error && err.name === 'Error'
        ? err.message
        : 'Bitte prüfe die Positionen und Pausenzeiten.'
    return
  }
  action.value = kind
  const active = () => request.value === client && base === offer.value && plan === draft.value
  try {
    if (kind === 'preview') {
      const quote = await reviewOffer(client, base, plan)
      if (active()) review.value = quote
    } else if (previous) {
      const receipt = await confirmOffer(client, base, plan, previous)
      if (!active()) return
      offer.value = receipt
      saved.value = true
      emit('saved')
    }
  } catch (e) {
    if (!active()) return
    const reason = commandFailure(e)
    if (reason.key === 'denied') {
      offer.value = undefined
      state.value = 'denied'
      return
    }
    locked.value = reason.key === 'conflict' || kind === 'save'
    error.value =
      reason.key === 'uncertain'
        ? kind === 'save'
          ? 'Die Bestätigung fehlt. Bitte lade die Vereinbarung neu.'
          : 'Die Vorschau ist nicht verfügbar. Prüfe Termine und Preisregeln.'
        : reason.text
  } finally {
    if (active()) action.value = undefined
  }
}
</script>
<template>
  <Disclosure v-if="allowed" v-model:open="open" label="Zusatzhonorare und Pausen" :disabled="busy">
    <AsyncState v-if="offer === undefined" :state="online ? state : 'unavailable'" @retry="reload" />
    <p v-else-if="offer === null" class="text-sm text-muted-foreground">
      Für diesen Auftrag ist keine gesonderte Kalkulation verfügbar.
    </p>
    <div v-else class="grid min-w-0 gap-4 text-sm">
      <p class="font-medium">
        Basis {{ offer.base_rate }} {{ offer.currency }} {{ rateNames[offer.rate_unit] }}
      </p>
      <TrainingBreakdown
        v-for="(row, i) in offer.accepted"
        :key="row.claim_id"
        :value="row.snapshot"
        :label="'Bestätigte Vereinbarung ' + (i + 1)"
      />
      <p v-if="!offer.editable" class="text-muted-foreground">
        Die Konditionen können für diesen Auftragsstand nicht mehr geändert werden.
      </p>
      <template v-else-if="draft && request">
        <TrainingPresets
          v-model="draft"
          :request="request"
          :offer="offer"
          :review="review"
          :disabled="busy || locked"
          @busy="savingPreset = $event"
        />
        <TrainingPlanForm v-model="draft" :offer="offer" :disabled="busy || locked" />
        <TrainingBreakdown
          v-if="review?.preview"
          :value="review.preview"
          :label="review.local ? 'Vorschau im Browser' : 'Geprüfte Vorschau'"
        />
        <p v-else-if="review" class="rounded-md border p-3">
          {{
            offer.plan
              ? 'Alle gespeicherten Zusatzpositionen werden entfernt.'
              : 'Es sind keine Zusatzpositionen ausgewählt.'
          }}
        </p>
        <TrainingBreakdown v-else-if="offer.preview" :value="offer.preview" label="Bisherige Aufteilung" />
        <div class="flex flex-wrap gap-2">
          <Button v-if="!review" variant="outline" :disabled="busy || locked" @click="run('preview')"
            >Aufteilung prüfen</Button
          >
          <Button
            v-else
            :disabled="busy || locked || (!offer.plan && !review.preview)"
            @click="run('save')"
            >{{ review.preview ? 'Geprüfte Aufteilung speichern' : 'Zusatzpositionen entfernen' }}</Button
          >
          <Button size="sm" variant="ghost" :disabled="busy" @click="reload">Verwerfen und neu laden</Button>
        </div>
        <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
        <p v-if="saved" role="status" class="text-success">Aufteilung gespeichert.</p>
      </template>
    </div>
  </Disclosure>
</template>
