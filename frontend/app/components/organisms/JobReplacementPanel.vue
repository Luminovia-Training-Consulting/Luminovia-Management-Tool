<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { money } from '~/lib/finance'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  isValidReplacementRequest,
  replacementModeLabels,
  replacementRateLabels,
  replacementStatusLabels,
  type ReplacementAssignment,
  type ReplacementCandidate,
  type ReplacementMode,
  type ReplacementOffer,
  type ReplacementRequestInput,
} from '~/lib/job-replacements'
import { jobTime } from '~/lib/jobs'

const props = defineProps<{
  open: boolean
  offers: ReplacementOffer[]
  assignments: ReplacementAssignment[]
  candidates: ReplacementCandidate[]
  candidatesBusy: boolean
  candidatesSearched: boolean
  state: 'loading' | 'denied' | 'unavailable'
  loaded: boolean
  busy: boolean
  notice: string
  error: string
}>()

const emit = defineEmits<{
  toggle: [open: boolean]
  retry: []
  refresh: []
  searchCandidates: [claimId: string, search: string]
  request: [payload: ReplacementRequestInput]
  claim: [offer: ReplacementOffer]
  cancel: [offer: ReplacementOffer]
}>()

const formOpen = ref(false)
const claimId = ref('')
const mode = ref<ReplacementMode>('open')
const reason = ref('')
const emergency = ref(false)
const candidateQuery = ref('')
const invitedUserIds = shallowRef<string[]>([])
const claimingId = ref('')
const agreed = ref(false)
const cancellingId = ref('')

const openOfferCount = computed(() => props.offers.filter((offer) => offer.status === 'open').length)
const canSubmitRequest = computed(() =>
  isValidReplacementRequest({
    claimId: claimId.value,
    reason: reason.value,
    mode: mode.value,
    invitedUserIds: mode.value === 'selected' ? invitedUserIds.value : [],
    emergency: emergency.value,
  }),
)

watch(claimId, () => {
  invitedUserIds.value = []
  candidateQuery.value = ''
})

watch(mode, (value) => {
  if (value === 'open') invitedUserIds.value = []
})

watch(
  () => props.assignments,
  (list) => {
    if (!list.some((item) => item.claim_id === claimId.value)) {
      claimId.value = list[0]?.claim_id ?? ''
    }
  },
  { immediate: true },
)

watch(
  () => props.notice,
  (value) => {
    if (value) {
      formOpen.value = false
      reason.value = ''
      emergency.value = false
      invitedUserIds.value = []
      claimingId.value = ''
      agreed.value = false
      cancellingId.value = ''
    }
  },
)

const assignmentItems = computed(() =>
  props.assignments.map((item) =>
    selectItem(`${item.title}${item.lecturer ? ' · ' + item.lecturer : ''}`, item.claim_id),
  ),
)
const modeItems: { label: string; value: ReplacementMode }[] = [
  { value: 'open', label: replacementModeLabels.open },
  { value: 'selected', label: replacementModeLabels.selected },
]

function onModeChange(value: unknown) {
  const next = modeItems.find((item) => item.value === String(value ?? ''))
  if (next) mode.value = next.value
}

function statusColor(status: ReplacementOffer['status']) {
  if (status === 'completed') return 'success'
  if (status === 'cancelled') return 'neutral'
  return 'warning'
}

function toggleInvitee(id: string) {
  invitedUserIds.value = invitedUserIds.value.includes(id)
    ? invitedUserIds.value.filter((item) => item !== id)
    : [...invitedUserIds.value, id]
}

function startClaim(id: string) {
  claimingId.value = id
  agreed.value = false
  cancellingId.value = ''
}

function startCancel(id: string) {
  cancellingId.value = id
  claimingId.value = ''
  agreed.value = false
}

function submitRequest() {
  if (!canSubmitRequest.value || props.busy) return
  emit('request', {
    claimId: claimId.value,
    reason: reason.value.trim(),
    mode: mode.value,
    invitedUserIds: mode.value === 'selected' ? invitedUserIds.value : [],
    emergency: emergency.value,
  })
}

function formatSession(zone: string, startsAt: string, endsAt: string) {
  try {
    return jobTime(zone, startsAt, endsAt)
  } catch {
    return jobTime('UTC', startsAt, endsAt)
  }
}
</script>

<template>
  <PortalDisclosure
    :open="open"
    class="rounded-xl"
    content-class="space-y-4"
    @toggle="emit('toggle', $event)"
  >
    <template #icon>
      <UIcon name="i-lucide-repeat-2" aria-hidden="true" class="size-4 shrink-0 text-primary" />
    </template>
    <template #summary>
      <span class="inline-flex flex-wrap items-center gap-2 font-medium">
        Vertretungsbörse
        <UBadge v-if="loaded && openOfferCount" color="warning" variant="soft"
          >{{ openOfferCount }} offen</UBadge
        >
      </span>
    </template>

    <div class="flex flex-wrap items-center justify-between gap-2">
      <p class="text-sm text-muted-foreground">
        Offene Vertretungen übernehmen oder eigene bevorstehende Aufträge zur Vertretung ausschreiben.
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-refresh-cw"
          class="rounded-full"
          :disabled="busy"
          @click="emit('refresh')"
        >
          Aktualisieren
        </UButton>
        <UButton
          v-if="loaded && assignments.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-plus"
          class="rounded-full"
          :disabled="busy"
          @click="formOpen = !formOpen"
        >
          {{ formOpen ? 'Formular schließen' : 'Vertretung anfragen' }}
        </UButton>
      </div>
    </div>

    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />

    <UCard
      v-if="formOpen && assignments.length"
      :class="[portalCardClass({ accent: 'peach' }), 'rounded-2xl bg-muted/30']"
      :ui="{ body: 'space-y-3 p-4' }"
    >
      <h3 class="font-display text-sm font-semibold">Neue Vertretung anfragen</h3>
      <form class="grid gap-3" @submit.prevent="submitRequest">
        <label class="grid gap-1 text-sm">
          Auftrag
          <USelect
            :model-value="toSelectValue(claimId)"
            :items="assignmentItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            @update:model-value="claimId = fromSelectValue($event)"
          />
        </label>
        <label class="grid gap-1 text-sm">
          Sichtbarkeit
          <USelect
            :model-value="mode"
            :items="modeItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            @update:model-value="onModeChange"
          />
        </label>
        <div v-if="mode === 'selected'" class="grid gap-2">
          <div class="flex flex-wrap items-end gap-2">
            <SearchField
              v-model="candidateQuery"
              label="Lehrkräfte suchen"
              placeholder="Lehrkraft suchen"
              maxlength="120"
              class="min-w-44 flex-1"
              :disabled="busy || candidatesBusy"
            />
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-search"
              class="rounded-full"
              :disabled="busy || candidatesBusy || !claimId"
              @click="emit('searchCandidates', claimId, candidateQuery)"
            >
              Suchen
            </UButton>
          </div>
          <p v-if="candidatesBusy" class="text-xs text-muted-foreground">Kandidaten werden geladen …</p>
          <p v-else-if="candidatesSearched && !candidates.length" class="text-xs text-muted-foreground">
            Keine geeigneten Lehrkräfte gefunden.
          </p>
          <div v-else-if="candidates.length" class="flex flex-wrap gap-2">
            <UButton
              v-for="person in candidates"
              :key="person.id"
              type="button"
              size="sm"
              class="rounded-full"
              :color="invitedUserIds.includes(person.id) ? 'primary' : 'neutral'"
              :variant="invitedUserIds.includes(person.id) ? 'solid' : 'outline'"
              :icon="invitedUserIds.includes(person.id) ? 'i-lucide-check' : undefined"
              :aria-pressed="invitedUserIds.includes(person.id)"
              :disabled="busy || (!invitedUserIds.includes(person.id) && invitedUserIds.length >= 50)"
              @click="toggleInvitee(person.id)"
            >
              {{ person.display_name }}
            </UButton>
          </div>
          <p class="text-xs text-muted-foreground">
            {{ invitedUserIds.length }} von maximal 50 Personen ausgewählt
          </p>
        </div>
        <UCheckbox v-model="emergency" :disabled="busy" label="Als dringende Vertretung kennzeichnen" />
        <label class="grid gap-1 text-sm">
          Begründung (mindestens 5 Zeichen)
          <UTextarea v-model="reason" minlength="5" maxlength="1000" required :disabled="busy" />
        </label>
        <div class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            size="sm"
            icon="i-lucide-repeat-2"
            class="rounded-full"
            :disabled="busy || !canSubmitRequest"
          >
            Anfrage veröffentlichen
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="formOpen = false"
          >
            Abbrechen
          </UButton>
        </div>
      </form>
    </UCard>

    <AsyncState v-if="!loaded" :state="state" @retry="emit('retry')" />
    <AsyncState v-else-if="!offers.length" state="empty" message="Aktuell keine Vertretungsangebote." />
    <ul v-else class="grid gap-3">
      <li v-for="offer in offers" :key="offer.id">
        <UCard
          :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl text-sm wrap-anywhere']"
          :ui="{ body: 'space-y-3 p-4' }"
        >
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="me-auto font-display font-semibold">{{ offer.title }}</h3>
            <UBadge :color="statusColor(offer.status)" variant="soft">{{
              replacementStatusLabels[offer.status]
            }}</UBadge>
            <UBadge v-if="offer.emergency" color="error" variant="soft">Dringend</UBadge>
            <UBadge color="neutral" variant="outline">{{ replacementModeLabels[offer.mode] }}</UBadge>
          </div>
          <div v-if="offer.sessions.length" class="space-y-1 text-muted-foreground">
            <p v-for="(slot, idx) in offer.sessions" :key="idx">
              {{ formatSession(offer.time_zone, slot.starts_at, slot.ends_at) }}
            </p>
          </div>
          <p v-if="offer.reason" class="whitespace-pre-line">{{ offer.reason }}</p>
          <div v-if="offer.quote" class="space-y-2 rounded-lg bg-muted/40 p-3">
            <p class="font-medium tabular-nums">
              Honorar {{ money(offer.quote.total_amount, offer.quote.currency) }} ·
              {{ replacementRateLabels[offer.quote.rate_unit] ?? offer.quote.rate_unit }}
            </p>
            <PortalDisclosure v-if="offer.quote.terms" trigger-class="text-xs font-medium py-2">
              <template #summary>Bedingungen · Version {{ offer.quote.terms_version }}</template>
              <p class="mt-2 whitespace-pre-wrap text-xs">{{ offer.quote.terms }}</p>
            </PortalDisclosure>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <template v-if="offer.can_claim && offer.quote">
              <template v-if="claimingId === offer.id">
                <div class="grid w-full gap-2 rounded-lg border border-hairline p-3">
                  <UCheckbox v-model="agreed" :disabled="busy">
                    <template #label>
                      Ich akzeptiere die Bedingungen (Version {{ offer.quote.terms_version }}) und übernehme
                      alle Termine verbindlich.
                    </template>
                  </UCheckbox>
                  <div class="flex flex-wrap gap-2">
                    <UButton
                      size="sm"
                      icon="i-lucide-check"
                      class="rounded-full"
                      :disabled="busy || !agreed"
                      @click="emit('claim', offer)"
                    >
                      Vertretung verbindlich übernehmen
                    </UButton>
                    <UButton
                      color="neutral"
                      variant="outline"
                      size="sm"
                      class="rounded-full"
                      :disabled="busy"
                      @click="claimingId = ''"
                    >
                      Abbrechen
                    </UButton>
                  </div>
                </div>
              </template>
              <UButton
                v-else
                size="sm"
                icon="i-lucide-repeat-2"
                class="rounded-full"
                :disabled="busy"
                @click="startClaim(offer.id)"
              >
                Vertretung übernehmen
              </UButton>
            </template>
            <template v-if="offer.can_cancel">
              <template v-if="cancellingId === offer.id">
                <UButton
                  color="error"
                  variant="solid"
                  size="sm"
                  icon="i-lucide-x"
                  class="rounded-full"
                  :disabled="busy"
                  @click="emit('cancel', offer)"
                >
                  Rückzug bestätigen
                </UButton>
                <UButton
                  color="neutral"
                  variant="outline"
                  size="sm"
                  class="rounded-full"
                  :disabled="busy"
                  @click="cancellingId = ''"
                >
                  Abbrechen
                </UButton>
              </template>
              <UButton
                v-else
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-x"
                class="rounded-full"
                :disabled="busy"
                @click="startCancel(offer.id)"
              >
                Angebot zurückziehen
              </UButton>
            </template>
          </div>
        </UCard>
      </li>
    </ul>
  </PortalDisclosure>
</template>
