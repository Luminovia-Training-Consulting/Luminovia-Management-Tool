<script setup lang="ts">
import { ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { useJobRequest } from '~/composables/useJobRequest'
import { useInstallation } from '~/composables/useInstallation'
import { readAppeals, reviewAppeal } from '~/lib/job-appeals'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Textarea from '~/components/ui/Textarea.vue'
const { capabilities } = useInstallation()
const pending = ref(true)
const { state, data, error, retry, busy, run } = useJobRequest(
  () => (capabilities.value?.edition === 'internal' ? String(pending.value) : undefined),
  (rpc, ctx) => {
    if (!ctx.permissions.includes('jobs.manage')) throw Object.assign(new Error('denied'), { code: '42501' })
    return readAppeals(rpc, pending.value)
  },
)
const selection = ref(''),
  reason = ref(''),
  review = ref<boolean>()
watch(data, () => {
  selection.value = reason.value = ''
  review.value = undefined
})
function more() {
  void run(
    (rpc, current) => readAppeals(rpc, current.pending, current),
    (result) => (data.value = result),
  )
}
function start(id: string) {
  selection.value = id
  reason.value = ''
  review.value = undefined
}
function confirm() {
  const approve = review.value
  if (approve === undefined) return
  void run(
    (rpc, current) => reviewAppeal(rpc, current, selection.value, approve, reason.value),
    () => retry.value++,
  )
}
</script>
<template>
  <section class="space-y-4">
    <header class="flex flex-wrap items-center gap-2">
      <h1 class="me-auto text-xl font-semibold">Einsprüche gegen Auftragsentfernungen</h1>
      <Button variant="outline" as-child
        ><RouterLink to="/job-board">Zur Auftragsverwaltung</RouterLink></Button
      >
      <Button variant="secondary" :aria-pressed="pending" :disabled="busy" @click="pending = !pending">{{
        pending ? 'Alle anzeigen' : 'Nur offene'
      }}</Button>
    </header>
    <AsyncState
      v-if="!data"
      :state="capabilities?.edition === 'internal' ? state : 'denied'"
      @retry="retry++"
    />
    <template v-else>
      <AsyncState v-if="!data.items.length" state="empty" />
      <Card v-for="item in data.items" :key="item.claim_id" class="space-y-3 [overflow-wrap:anywhere]">
        <RouterLink
          :to="{ path: '/jobs', query: { job: item.job_id } }"
          class="font-semibold text-primary underline"
          >{{ item.title }}</RouterLink
        >
        <p class="text-sm">
          {{ item.display_name }} · {{ new Date(item.created_at).toLocaleString('de-DE') }}
        </p>
        <p v-if="item.removal_reason">Grund der Entfernung · {{ item.removal_reason }}</p>
        <p>Einspruch · {{ item.reason }}</p>
        <p v-if="item.decision !== null">
          {{ item.decision ? 'Angenommen' : 'Abgelehnt' }} · {{ item.decision_reason }}
        </p>
        <Button v-else-if="selection !== item.claim_id" :disabled="busy" @click="start(item.claim_id)"
          >Prüfen</Button
        >
        <div v-else class="grid gap-3">
          <label
            >Entscheidung begründen<Textarea
              v-model="reason"
              minlength="5"
              maxlength="1000"
              :disabled="busy || review !== undefined"
          /></label>
          <div v-if="review === undefined" class="flex flex-wrap gap-2">
            <Button :disabled="reason.trim().length < 5" @click="review = true">Annehmen</Button
            ><Button variant="outline" :disabled="reason.trim().length < 5" @click="review = false"
              >Ablehnen</Button
            >
          </div>
          <div v-else class="flex flex-wrap gap-2">
            <Button :disabled="busy" @click="confirm">{{
              review ? 'Annahme bestätigen' : 'Ablehnung bestätigen'
            }}</Button
            ><Button variant="outline" :disabled="busy" @click="review = undefined">Zurück</Button>
          </div>
          <p v-if="error" role="alert">{{ error }}</p>
        </div></Card
      >
      <Button v-if="data.more" :disabled="busy" variant="outline" @click="more"
        >Weitere Einsprüche laden</Button
      >
      <p v-if="error && !selection" role="alert">{{ error }}</p>
    </template>
  </section>
</template>
