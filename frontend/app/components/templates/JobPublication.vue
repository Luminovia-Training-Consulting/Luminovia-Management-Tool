<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import {
  publication,
  publicationPeople,
  preparePublication,
  applyPublication,
  audiences,
  publicationLabels,
  type Person,
  type Action,
} from '~/lib/job-management'
import { dateTime } from '../../../shared/courses/dates'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
const props = defineProps<{ job: string }>()
const audienceItems: PortalSelectItem[] = Object.entries(audiences).map(([key, label]) =>
  selectItem(label, key),
)
const emit = defineEmits<{ changed: [] }>()
const open = ref(false)
const { busy, state, data, retry, error, run } = useScopedAction(
  () => (open.value ? props.job : undefined),
  (rpc) => publication(rpc, props.job),
)
const audience = ref('marketplace'),
  opens = ref(''),
  until = ref(''),
  search = ref('')
const choices = shallowRef<Person[]>([]),
  people = shallowRef<Person[]>([])
const candidatesLoading = ref(false),
  candidatesLoaded = ref(false)
const review = shallowRef<Action>(),
  invalid = ref(false)
const restricted = computed(() => audience.value !== 'marketplace')
const availableChoices = computed(() =>
  choices.value.filter((p) => !people.value.some((item) => item.id === p.id)),
)
const names = computed(() => people.value.map((p) => p.name).join(', '))
const canSchedule = computed(
  () => data.value?.can_schedule && data.value.state !== 'active' && data.value.state !== 'scheduled',
)
watch(data, () => {
  people.value = []
  choices.value = []
  candidatesLoading.value = false
  candidatesLoaded.value = false
  search.value = opens.value = until.value = ''
  review.value = undefined
  invalid.value = false
  audience.value = 'marketplace'
})
function lookup() {
  candidatesLoading.value = true
  candidatesLoaded.value = false
  void run(
    (rpc) => publicationPeople(rpc, props.job, search.value),
    (result) => {
      choices.value = result
      candidatesLoaded.value = true
    },
  ).finally(() => {
    candidatesLoading.value = false
  })
}
watch(restricted, (yes) => {
  if (yes && data.value) lookup()
})
function prepare() {
  if (!data.value) return
  invalid.value = false
  try {
    review.value = preparePublication(data.value, audience.value, opens.value, until.value, people.value)
  } catch {
    invalid.value = true
  }
}
function toggle(value: boolean) {
  open.value = value
}
function submit() {
  const command = review.value
  if (!command) return
  void run(
    (rpc, current, key) => applyPublication(rpc, props.job, current, command, key),
    (receipt) => {
      data.value = receipt
      emit('changed')
    },
  )
}
</script>
<template>
  <PortalDisclosure
    :open="open"
    label="Veröffentlichung und Einladungen"
    class="rounded-lg text-sm [overflow-wrap:anywhere]"
    content-class="space-y-3"
    @toggle="toggle"
  >
    <AsyncState v-if="!data" :state="state" @retry="retry++" />
    <template v-else>
      <p>{{ data.state ? publicationLabels[data.state] : 'Kein Zeitplan' }} · {{ data.time_zone }}</p>
      <p v-if="data.audience">{{ audiences[data.audience] }}</p>
      <p v-if="data.opens_at">Beginn · {{ dateTime(data.opens_at, 'de', data.time_zone) }}</p>
      <p v-if="data.selection_ends_at">
        Auswahl bis {{ dateTime(data.selection_ends_at, 'de', data.time_zone) }}
      </p>
      <template v-if="review">
        <div v-if="review.kind === 'schedule'" class="space-y-2">
          <strong>{{ audiences[review.payload.audience] }}</strong>
          <p>
            Beginn ·
            {{ review.payload.opens_at ? dateTime(review.payload.opens_at, 'de', data.time_zone) : 'Sofort' }}
          </p>
          <p v-if="review.payload.selection_ends_at">
            Auswahl bis {{ dateTime(review.payload.selection_ends_at, 'de', data.time_zone) }}
          </p>
          <p v-if="review.payload.lecturer_ids.length">{{ names }}</p>
        </div>
        <p v-else-if="review.kind === 'cancel'">Veröffentlichungsplan zurückziehen?</p>
        <p v-else>
          Einladung zurückziehen für
          {{
            data.invitees.find(
              (person) => review?.kind === 'cancel_invitation' && person.id === review.payload.lecturer_id,
            )?.name
          }}?
        </p>
        <div class="flex flex-wrap gap-2">
          <UButton type="button" :disabled="busy" @click="submit">Bestätigen</UButton
          ><UButton
            type="button"
            :disabled="busy"
            color="neutral"
            variant="outline"
            @click="review = undefined"
            >Abbrechen</UButton
          >
        </div>
      </template>
      <template v-else>
        <div v-for="person in data.invitees" :key="person.id" class="space-y-1">
          <p>{{ person.name }} · {{ publicationLabels[person.status] }}</p>
          <UButton
            v-if="person.status === 'available' || person.status === 'scheduled'"
            color="neutral"
            variant="outline"
            size="sm"
            @click="review = { kind: 'cancel_invitation', payload: { lecturer_id: person.id } }"
            >Einladung zurückziehen</UButton
          >
        </div>
        <UButton
          v-if="data.state === 'scheduled' || (data.state === 'active' && data.can_schedule)"
          color="neutral"
          variant="outline"
          @click="review = { kind: 'cancel', payload: {} }"
          >Zeitplan zurückziehen</UButton
        >
        <form v-if="canSchedule" @submit.prevent="prepare">
          <fieldset class="grid min-w-0 gap-3" :disabled="busy">
            <label
              >Zielgruppe<USelect
                v-model="audience"
                :items="audienceItems"
                value-key="value"
                label-key="label"
                class="w-full"
            /></label>
            <label
              >Beginn (leer für sofort)<UInput v-model="opens" type="datetime-local" class="w-full"
            /></label>
            <template v-if="restricted">
              <label
                >{{ audience === 'priority' ? 'Vorrang bis' : 'Angebot gültig bis'
                }}<UInput v-model="until" type="datetime-local" class="w-full" required
              /></label>
              <label
                >Lehrkraft suchen<UInput
                  v-model="search"
                  type="search"
                  class="w-full"
                  :maxlength="120"
                  @keydown.enter.prevent="lookup"
              /></label>
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                :disabled="busy || candidatesLoading"
                @click="lookup"
                >{{ candidatesLoading ? 'Suche läuft …' : 'Personen suchen' }}</UButton
              >
              <p v-if="candidatesLoading" role="status" class="text-xs text-muted">
                Kandidaten werden geladen …
              </p>
              <div v-else-if="availableChoices.length" class="max-h-40 space-y-1 overflow-auto">
                <UButton
                  v-for="person in availableChoices"
                  :key="person.id"
                  type="button"
                  class="w-full justify-start"
                  size="sm"
                  color="neutral"
                  variant="outline"
                  :disabled="people.length >= 40"
                  @click="people = [...people, person]"
                  ><span class="truncate">+ {{ person.name }}</span></UButton
                >
              </div>
              <p v-else-if="candidatesLoaded" class="text-xs text-muted">
                {{
                  choices.length
                    ? 'Alle gefundenen Lehrkräfte sind bereits ausgewählt.'
                    : 'Keine passenden Lehrkräfte gefunden.'
                }}
              </p>
              <strong>Auswahl · {{ people.length }}/40</strong>
              <UButton
                v-for="person in people"
                :key="person.id"
                type="button"
                size="sm"
                color="neutral"
                variant="soft"
                class="min-w-0"
                @click="people = people.filter((p) => p.id !== person.id)"
                ><span class="truncate">{{ person.name }} entfernen</span></UButton
              >
            </template>
            <UButton type="submit">Veröffentlichung prüfen</UButton>
            <p v-if="invalid" role="alert">Zeitraum und ausgewählte Personen prüfen.</p>
          </fieldset>
        </form>
      </template>
      <p v-if="error" role="alert">{{ error }}</p>
    </template>
  </PortalDisclosure>
</template>
