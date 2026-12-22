<script setup lang="ts">
import { Check, Plus, RefreshCw, Repeat2, Search, X } from 'lucide-vue-next'
import { computed, ref, shallowRef, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { money } from '~/lib/finance'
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

function statusVariant(status: ReplacementOffer['status']) {
  if (status === 'completed') return 'success'
  if (status === 'cancelled') return 'secondary'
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
  <Disclosure :open="open" class="rounded-xl" content-class="space-y-4" @toggle="emit('toggle', $event)">
    <template #icon>
      <Repeat2 aria-hidden="true" class="size-4 shrink-0 text-primary" />
    </template>
    <template #summary>
      <span class="inline-flex flex-wrap items-center gap-2 font-medium">
        Vertretungsbörse
        <Badge v-if="loaded && openOfferCount" variant="warning">{{ openOfferCount }} offen</Badge>
      </span>
    </template>

    <div class="flex flex-wrap items-center justify-between gap-2">
      <p class="text-sm text-muted-foreground">
        Offene Vertretungen übernehmen oder eigene bevorstehende Aufträge zur Vertretung ausschreiben.
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="emit('refresh')">
          <RefreshCw aria-hidden="true" />Aktualisieren
        </Button>
        <Button
          v-if="loaded && assignments.length"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="formOpen = !formOpen"
        >
          <Plus aria-hidden="true" />{{ formOpen ? 'Formular schließen' : 'Vertretung anfragen' }}
        </Button>
      </div>
    </div>

    <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    <Alert v-if="error" tone="destructive">{{ error }}</Alert>

    <Card v-if="formOpen && assignments.length" accent="peach" class="space-y-3 rounded-2xl bg-muted/30 p-4">
      <h3 class="font-display text-sm font-semibold">Neue Vertretung anfragen</h3>
      <form class="grid gap-3" @submit.prevent="submitRequest">
        <label class="grid gap-1 text-sm">
          Auftrag
          <Select v-model="claimId" :disabled="busy">
            <option v-for="item in assignments" :key="item.claim_id" :value="item.claim_id">
              {{ item.title }}{{ item.lecturer ? ' · ' + item.lecturer : '' }}
            </option>
          </Select>
        </label>
        <label class="grid gap-1 text-sm">
          Sichtbarkeit
          <Select v-model="mode" :disabled="busy">
            <option value="open">{{ replacementModeLabels.open }}</option>
            <option value="selected">{{ replacementModeLabels.selected }}</option>
          </Select>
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
            <Button
              type="button"
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="busy || candidatesBusy || !claimId"
              @click="emit('searchCandidates', claimId, candidateQuery)"
            >
              <Search aria-hidden="true" />Suchen
            </Button>
          </div>
          <p v-if="candidatesBusy" class="text-xs text-muted-foreground">Kandidaten werden geladen …</p>
          <p v-else-if="candidatesSearched && !candidates.length" class="text-xs text-muted-foreground">
            Keine geeigneten Lehrkräfte gefunden.
          </p>
          <div v-else-if="candidates.length" class="flex flex-wrap gap-2">
            <Button
              v-for="person in candidates"
              :key="person.id"
              type="button"
              size="sm"
              shape="pill"
              :variant="invitedUserIds.includes(person.id) ? 'default' : 'outline'"
              :aria-pressed="invitedUserIds.includes(person.id)"
              :disabled="busy || (!invitedUserIds.includes(person.id) && invitedUserIds.length >= 50)"
              @click="toggleInvitee(person.id)"
            >
              <Check v-if="invitedUserIds.includes(person.id)" aria-hidden="true" />
              {{ person.display_name }}
            </Button>
          </div>
          <p class="text-xs text-muted-foreground">
            {{ invitedUserIds.length }} von maximal 50 Personen ausgewählt
          </p>
        </div>
        <Checkbox v-model="emergency" :disabled="busy">Als dringende Vertretung kennzeichnen</Checkbox>
        <label class="grid gap-1 text-sm">
          Begründung (mindestens 5 Zeichen)
          <Textarea v-model="reason" minlength="5" maxlength="1000" required :disabled="busy" />
        </label>
        <div class="flex flex-wrap gap-2">
          <Button type="submit" size="sm" shape="pill" :disabled="busy || !canSubmitRequest">
            <Repeat2 aria-hidden="true" />Anfrage veröffentlichen
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy"
            @click="formOpen = false"
          >
            Abbrechen
          </Button>
        </div>
      </form>
    </Card>

    <AsyncState v-if="!loaded" :state="state" @retry="emit('retry')" />
    <AsyncState v-else-if="!offers.length" state="empty" message="Aktuell keine Vertretungsangebote." />
    <ul v-else class="grid gap-3">
      <li v-for="offer in offers" :key="offer.id">
        <Card accent="blue" class="space-y-3 rounded-2xl p-4 text-sm wrap-anywhere">
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="me-auto font-display font-semibold">{{ offer.title }}</h3>
            <Badge :variant="statusVariant(offer.status)">{{ replacementStatusLabels[offer.status] }}</Badge>
            <Badge v-if="offer.emergency" variant="destructive">Dringend</Badge>
            <Badge variant="outline">{{ replacementModeLabels[offer.mode] }}</Badge>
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
            <Disclosure v-if="offer.quote.terms" trigger-class="text-xs font-medium py-2">
              <template #summary>Bedingungen · Version {{ offer.quote.terms_version }}</template>
              <p class="mt-2 whitespace-pre-wrap text-xs">{{ offer.quote.terms }}</p>
            </Disclosure>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <template v-if="offer.can_claim && offer.quote">
              <template v-if="claimingId === offer.id">
                <div class="grid w-full gap-2 rounded-lg border border-hairline p-3">
                  <Checkbox v-model="agreed" :disabled="busy">
                    Ich akzeptiere die Bedingungen (Version {{ offer.quote.terms_version }}) und übernehme
                    alle Termine verbindlich.
                  </Checkbox>
                  <div class="flex flex-wrap gap-2">
                    <Button size="sm" shape="pill" :disabled="busy || !agreed" @click="emit('claim', offer)">
                      <Check aria-hidden="true" />Vertretung verbindlich übernehmen
                    </Button>
                    <Button
                      variant="outline"
                      size="sm"
                      shape="pill"
                      :disabled="busy"
                      @click="claimingId = ''"
                    >
                      Abbrechen
                    </Button>
                  </div>
                </div>
              </template>
              <Button v-else size="sm" shape="pill" :disabled="busy" @click="startClaim(offer.id)">
                <Repeat2 aria-hidden="true" />Vertretung übernehmen
              </Button>
            </template>
            <template v-if="offer.can_cancel">
              <template v-if="cancellingId === offer.id">
                <Button
                  variant="destructive"
                  size="sm"
                  shape="pill"
                  :disabled="busy"
                  @click="emit('cancel', offer)"
                >
                  <X aria-hidden="true" />Rückzug bestätigen
                </Button>
                <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="cancellingId = ''">
                  Abbrechen
                </Button>
              </template>
              <Button
                v-else
                variant="outline"
                size="sm"
                shape="pill"
                :disabled="busy"
                @click="startCancel(offer.id)"
              >
                <X aria-hidden="true" />Angebot zurückziehen
              </Button>
            </template>
          </div>
        </Card>
      </li>
    </ul>
  </Disclosure>
</template>
