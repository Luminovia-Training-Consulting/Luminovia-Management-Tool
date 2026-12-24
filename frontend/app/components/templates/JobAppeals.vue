<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { useInstallation } from '~/composables/useInstallation'
import { downloadCsv } from '~/lib/csv-export'
import { readAppeals, reviewAppeal } from '~/lib/job-appeals'
import { formatDateTimeDe } from '~/lib/format-cache'
import { invalidateDomainQueries } from '~/lib/query-client'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
const { capabilities } = useInstallation()
const pending = ref(true)
const search = ref('')
const statusFilter = ref<'all' | 'open' | 'approved' | 'rejected'>('open')
const statusFilterItems: PortalSelectItem[] = [
  selectItem('Nur offene', 'open'),
  selectItem('Alle Status', 'all'),
  selectItem('Angenommen', 'approved'),
  selectItem('Abgelehnt', 'rejected'),
]
function onStatusFilterChange(value: unknown) {
  if (value === 'all' || value === 'open' || value === 'approved' || value === 'rejected') {
    statusFilter.value = value
  }
}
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
        <UButton
          to="/job-board"
          color="neutral"
          variant="outline"
          icon="i-lucide-arrow-left"
          class="rounded-full"
          >Zur Auftragsverwaltung</UButton
        >
        <UButton
          v-if="filteredItems.length"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="exportAppealsCsv"
        >
          CSV exportieren
        </UButton>
        <UButton
          color="primary"
          variant="soft"
          class="rounded-full"
          :aria-pressed="pending"
          :disabled="busy"
          @click="pending = !pending"
        >
          {{ pending ? 'Alle anzeigen' : 'Nur offene' }}
        </UButton>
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
        <USelect
          :model-value="statusFilter"
          :items="statusFilterItems"
          value-key="value"
          label-key="label"
          aria-label="Status filtern"
          class="w-auto min-w-40"
          @update:model-value="onStatusFilterChange"
        />
      </div>
      <AsyncState v-if="!filteredItems.length" state="empty" />
      <UCard
        v-for="item in filteredItems"
        :key="item.claim_id"
        :class="[
          portalCardClass({
            accent: item.decision === null ? 'yellow' : item.decision ? 'mint' : 'pink',
          }),
          'list-row-virtual wrap-anywhere',
        ]"
        :ui="{ body: 'space-y-3' }"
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
          <UBadge
            :color="item.decision === null ? 'warning' : item.decision ? 'success' : 'error'"
            variant="subtle"
          >
            {{ item.decision === null ? 'Offen' : item.decision ? 'Angenommen' : 'Abgelehnt' }}
          </UBadge>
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
        <UButton
          v-else-if="selection !== item.claim_id"
          color="neutral"
          variant="outline"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
          :disabled="busy"
          @click="start(item.claim_id)"
          >Prüfen</UButton
        >
        <div v-else class="grid gap-3">
          <FieldLabel label="Entscheidung begründen">
            <UTextarea
              v-model="reason"
              class="w-full"
              :minlength="5"
              :maxlength="1000"
              :disabled="busy || review !== undefined"
            />
          </FieldLabel>
          <div v-if="review === undefined" class="flex flex-wrap gap-2">
            <UButton class="rounded-full" :disabled="reason.trim().length < 5" @click="review = true"
              >Annehmen</UButton
            >
            <UButton
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="reason.trim().length < 5"
              @click="review = false"
              >Ablehnen</UButton
            >
          </div>
          <div v-else class="flex flex-wrap gap-2">
            <UButton
              class="rounded-full"
              :color="review ? 'primary' : 'error'"
              :disabled="busy"
              @click="confirm"
            >
              {{ review ? 'Annahme bestätigen' : 'Ablehnung bestätigen' }}
            </UButton>
            <UButton
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="review = undefined"
              >Zurück</UButton
            >
          </div>
          <UAlert v-if="error" color="error" variant="subtle" role="alert" :title="error" />
        </div>
      </UCard>
      <InfiniteSentinel v-if="data.more && !busy && !error" @visible="more" />
      <UAlert v-if="error && !selection" color="error" variant="subtle" role="alert" :title="error" />
    </template>
  </section>
</template>
