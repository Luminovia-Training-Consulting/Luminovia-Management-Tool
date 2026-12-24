<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import type { Person } from '~/lib/people-directory'
import type { PeopleContext } from '~/lib/people-details'
import { mayEditCompensation, readCompensation, saveCompensation, type PayDraft } from '~/lib/compensation'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useScopedRead } from '~/composables/useScopedRead'
import { commandFailure } from '~/lib/review-command'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CompensationForm from '~/components/organisms/CompensationForm.vue'
const props = defineProps<{ ctx: PeopleContext; person: Person }>()
const allowed = computed(() => mayEditCompensation(props.ctx, props.person))
const open = ref(false)
const { request, online } = useScopedRpc(() => open.value && allowed.value)
const { value, state, reload } = useScopedRead(request, () => props.person.id, readCompensation, 0, {
  cacheKey: 'lecturer-compensation',
})
const busy = ref(false),
  saved = ref(false),
  issue = ref('')
watch(
  [() => props.ctx, () => props.person.id],
  () => {
    open.value = false
  },
  { flush: 'sync' },
)
watch(
  request,
  () => {
    saved.value = busy.value = false
    issue.value = ''
  },
  { flush: 'sync' },
)
function retry() {
  issue.value = ''
  saved.value = false
  reload()
}
async function save(draft: PayDraft) {
  const rpc = request.value,
    row = value.value,
    id = props.person.id
  if (!rpc || !row || busy.value || issue.value || !allowed.value) return
  busy.value = true
  saved.value = false
  try {
    const fresh = await saveCompensation(rpc, id, row, draft)
    if (request.value === rpc && value.value === row && props.person.id === id) {
      value.value = fresh
      saved.value = true
    }
  } catch (error) {
    if (request.value !== rpc || id !== props.person.id) return
    const reason = commandFailure(error)
    if (reason.key === 'denied') {
      value.value = undefined
      state.value = 'denied'
    } else
      issue.value =
        reason.key === 'uncertain' ? 'Die Bestätigung fehlt. Bitte lade die Vereinbarung neu.' : reason.text
  } finally {
    if (rpc === request.value) busy.value = false
  }
}
</script>
<template>
  <PortalDisclosure v-if="allowed" v-model:open="open" label="Dozentenhonorar" class="mt-3" :disabled="busy">
    <CompensationForm
      v-if="value"
      :key="person.id + '/' + value.version"
      :value="value"
      :busy="busy"
      :locked="!!issue"
      @save="save"
    />
    <AsyncState v-else :state="online ? state : 'unavailable'" @retry="retry" />
    <p v-if="saved" role="status" class="mt-2 text-sm text-success">Honorar gespeichert.</p>
    <div v-if="issue" role="alert" class="mt-2 flex flex-wrap items-center gap-2 text-sm text-danger">
      {{ issue }}
      <UButton size="sm" color="neutral" variant="outline" @click="retry">Honorar neu laden</UButton>
    </div>
  </PortalDisclosure>
</template>
