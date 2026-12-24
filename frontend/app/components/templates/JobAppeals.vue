<script setup lang="ts">
import { ArrowLeft, Download } from 'lucide-vue-next'
import { computed, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { useInstallation } from '~/composables/useInstallation'
import { downloadCsv } from '~/lib/csv-export'
import { readAppeals, reviewAppeal } from '~/lib/job-appeals'
import { formatDateTimeDe } from '~/lib/format-cache'
import { invalidateDomainQueries } from '~/lib/query-client'
const { capabilities } = useInstallation()
const pending = ref(true)
const search = ref('')
const statusFilter = ref<'all' | 'open' | 'approved' | 'rejected'>('open')
watch(statusFilter, (next) => {
  const wantPending = next === 'open'
  if (pending.value !== wantPending) pending.value = wantPending
})
watch(pending, (isPending) => {
  if (isPending && statusFilter.value !== 'open') statusFilter.value = 'open'
  else if (!isPending && statusFilter.value === 'open') statusFilter.value = 'all'
})
const { state, data, error, retry, busy, run } = useScopedAction(
  () => (capabilities.value?.edition === 'internal' ? String(pending.value) : undefined),
  (rpc, ctx) => {
    if (!ctx.permissions.includes('jobs.manage')) throw Object.assign(new Error('denied'), { code: '42501' })
    return readAppeals(rpc, pending.value)
  },
)
const filteredItems = computed(() => {
  const rows = data.value?.items ?? []
  const term = search.value.trim().toLocaleLowerCase('de')
  return rows.filter((item) => {
    if (statusFilter.value === 'open' && item.decision !== null) return false
    if (statusFilter.value === 'approved' && item.decision !== true) return false
    if (statusFilter.value === 'rejected' && item.decision !== false) return false
    if (!term) return true
    return [item.title, item.display_name, item.reason, item.removal_reason ?? '', item.decision_reason ?? '']
      .join(' ')
      .toLocaleLowerCase('de')
      .includes(term)
  })
})
function exportAppealsCsv() {
  if (!filteredItems.value.length) return
  downloadCsv(
    'luminovia-einsprueche.csv',
    ['Auftrag', 'Person', 'Erstellt am', 'Status', 'Entfernungsgrund', 'Einspruch', 'Entscheidung'],
    filteredItems.value.map((item) => [
      item.title,
      item.display_name,
      formatDateTimeDe(item.created_at),
      item.decision === null ? 'Offen' : item.decision ? 'Angenommen' : 'Abgelehnt',
      item.removal_reason ?? '',
      item.reason,
      item.decision_reason ?? '',
    ]),
  )
}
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
    () => {
      invalidateDomainQueries('orders:', 'agenda', 'dashboard', 'cq:')
      retry.value++
    },
  )
}
</script>
<template>
  <section class="space-y-4">
    <PageHeader
      :level="2"
      accent="pink"
      eyebrow="Auftragsverwaltung"
      title="Einsprüche gegen Auftragsentfernungen"
      description="Entfernungsgründe prüfen und Entscheidungen nachvollziehbar dokumentieren."
    >
      <template #actions>
        <Button variant="outline" shape="pill" as-child>
          <RouterLink to="/job-board"><ArrowLeft aria-hidden="true" />Zur Auftragsverwaltung</RouterLink>
        </Button>
        <Button
          v-if="filteredItems.length"
          variant="outline"
          shape="pill"
          :disabled="busy"
          @click="exportAppealsCsv"
        >
          <Download aria-hidden="true" />
          CSV exportieren
        </Button>
        <Button
          variant="tinted"
          shape="pill"
          :aria-pressed="pending"
          :disabled="busy"
          @click="pending = !pending"
        >
          {{ pending ? 'Alle anzeigen' : 'Nur offene' }}
        </Button>
      </template>
    </PageHeader>
    <AsyncState
      v-if="!data"
      :state="!capabilities ? 'loading' : capabilities.edition === 'internal' ? state : 'denied'"
      @retry="retry++"
    />
    <template v-else>
      <div class="flex flex-wrap items-center gap-2">
        <SearchField
          v-model="search"
          class="min-w-48 flex-1"
          label="Einsprüche durchsuchen"
          placeholder="Auftrag, Person oder Begründung suchen …"
        />
        <Select v-model="statusFilter" aria-label="Status filtern" class="w-auto min-w-40">
          <option value="open">Nur offene</option>
          <option value="all">Alle Status</option>
          <option value="approved">Angenommen</option>
          <option value="rejected">Abgelehnt</option>
        </Select>
      </div>
      <AsyncState v-if="!filteredItems.length" state="empty" />
      <Card
        v-for="item in filteredItems"
        :key="item.claim_id"
        :accent="item.decision === null ? 'yellow' : item.decision ? 'mint' : 'pink'"
        class="list-row-virtual space-y-3 rounded-2xl wrap-anywhere"
      >
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="min-w-0 space-y-1">
            <RouterLink
              :to="{ path: '/jobs', query: { job: item.job_id } }"
              class="font-display font-semibold text-primary hover:underline"
              >{{ item.title }}</RouterLink
            >
            <p class="text-sm text-muted-foreground tabular-nums">
              {{ item.display_name }} · {{ formatDateTimeDe(item.created_at) }}
            </p>
          </div>
          <Badge :variant="item.decision === null ? 'warning' : item.decision ? 'success' : 'destructive'">
            {{ item.decision === null ? 'Offen' : item.decision ? 'Angenommen' : 'Abgelehnt' }}
          </Badge>
        </div>
        <div class="space-y-2 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 text-sm">
          <p v-if="item.removal_reason">
            <span class="font-semibold">Grund der Entfernung ·</span> {{ item.removal_reason }}
          </p>
          <p><span class="font-semibold">Einspruch ·</span> {{ item.reason }}</p>
        </div>
        <p v-if="item.decision !== null && item.decision_reason" class="text-sm text-muted-foreground">
          {{ item.decision_reason }}
        </p>
        <Button
          v-else-if="selection !== item.claim_id"
          variant="accent"
          shape="pill"
          :disabled="busy"
          @click="start(item.claim_id)"
          >Prüfen</Button
        >
        <div v-else class="grid gap-3">
          <FieldLabel label="Entscheidung begründen">
            <Textarea
              v-model="reason"
              minlength="5"
              maxlength="1000"
              :disabled="busy || review !== undefined"
            />
          </FieldLabel>
          <div v-if="review === undefined" class="flex flex-wrap gap-2">
            <Button shape="pill" :disabled="reason.trim().length < 5" @click="review = true">Annehmen</Button>
            <Button
              variant="outline"
              shape="pill"
              :disabled="reason.trim().length < 5"
              @click="review = false"
              >Ablehnen</Button
            >
          </div>
          <div v-else class="flex flex-wrap gap-2">
            <Button
              shape="pill"
              :variant="review ? 'default' : 'destructive'"
              :disabled="busy"
              @click="confirm"
            >
              {{ review ? 'Annahme bestätigen' : 'Ablehnung bestätigen' }}
            </Button>
            <Button variant="outline" shape="pill" :disabled="busy" @click="review = undefined"
              >Zurück</Button
            >
          </div>
          <Alert v-if="error" tone="destructive">{{ error }}</Alert>
        </div>
      </Card>
      <InfiniteSentinel v-if="data.more && !busy && !error" @visible="more" />
      <Alert v-if="error && !selection" tone="destructive">{{ error }}</Alert>
    </template>
  </section>
</template>
