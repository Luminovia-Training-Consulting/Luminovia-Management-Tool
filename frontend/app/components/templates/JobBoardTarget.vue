<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { RouterLink } from 'vue-router'
import { ref, watch, computed } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { boardTarget, decideWithdrawal, type WithdrawalCase } from '~/lib/job-board'
import { jobId } from '~/lib/jobs'
import JobStaffing from '~/components/templates/JobStaffing.vue'
import JobPublication from '~/components/templates/JobPublication.vue'
import JobRequirements from '~/components/templates/JobRequirements.vue'
import JobBriefing from '~/components/templates/JobBriefing.vue'
import JobOverview from '~/components/organisms/JobOverview.vue'
import JobWithdrawals from '~/components/organisms/JobWithdrawals.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
const route = useRoute(),
  router = useRouter()
const id = computed(() => jobId(route.query.job))
const valid = computed(
  () => id.value && (route.query.withdrawal === undefined || jobId(route.query.withdrawal)),
)
const { state, data, busy, error, retry, run } = useScopedAction(
  () => (valid.value ? route.fullPath : undefined),
  (_, ctx) => boardTarget(ctx, route.query.job, route.query.withdrawal),
)
const open = ref(false),
  saved = ref('')
const selected = computed(() => data.value?.requests.items.find((r) => r.id === data.value?.requested))
watch(data, (value) => {
  open.value = !!value && !!value.requests.items.length && (!value.requested || !!selected.value)
})
function close() {
  if (!busy.value) open.value = false
}
function changed(job: string) {
  if (job !== id.value) void router.push({ path: '/job-board', query: { job } })
  else retry.value++
}
function decide(item: WithdrawalCase, approve: boolean, reason: string) {
  if (!data.value?.requests.items.includes(item)) return
  void run(
    (_, current, key) =>
      decideWithdrawal(current.ctx, item, approve, reason, key([item.id, approve, reason.trim()])),
    () => {
      saved.value = approve ? 'Rückgabe genehmigt.' : 'Rückgabe abgelehnt.'
      retry.value++
    },
  )
}
</script>
<template>
  <section class="mx-auto max-w-4xl space-y-4">
    <template v-if="!valid || !data">
      <header class="flex flex-wrap gap-2">
        <Button variant="outline" shape="pill" as-child
          ><RouterLink to="/job-board">Zur Auftragsverwaltung</RouterLink></Button
        >
      </header>
      <AsyncState v-if="!valid" state="denied" message="Ungültiger Auftragslink." />
      <AsyncState v-else :state="state" @retry="retry++" />
    </template>
    <template v-else>
      <PageHeader :level="2" accent="peach" eyebrow="Auftragsverwaltung" :title="data.detail.title">
        <template #actions>
          <Button variant="outline" shape="pill" as-child
            ><RouterLink to="/job-board">Zur Auftragsverwaltung</RouterLink></Button
          >
          <Button variant="outline" shape="pill" as-child
            ><RouterLink :to="{ path: '/jobs', query: { job: data.detail.id } }"
              >Angebot öffnen</RouterLink
            ></Button
          >
        </template>
      </PageHeader>
      <Alert v-if="saved" tone="success">{{ saved }}</Alert>
      <Alert v-else-if="data.requested && !selected" tone="warning">
        Dieser Antrag steht nicht zur Prüfung bereit.
      </Alert>
      <Button v-if="data.requests.items.length" shape="pill" @click="open = true"
        >Rückgaben prüfen · {{ data.requests.items.length }}</Button
      >
      <p v-else class="text-sm text-muted-foreground">Keine offenen Rückgaben zur Prüfung.</p>
      <JobOverview :job="data.detail" verified />
      <JobStaffing :job="data.detail" @changed="changed" />
      <JobPublication :job="data.detail.id" @changed="retry++" />
      <JobRequirements :job="data.detail.id" />
      <JobBriefing :job="data.detail" />
      <JobWithdrawals
        v-if="open"
        :preferred="selected?.id"
        :limited="data.requests.limited"
        :items="data.requests.items"
        :busy="busy"
        :failed="!!error"
        @close="close"
        @decide="decide"
      />
    </template>
  </section>
</template>
