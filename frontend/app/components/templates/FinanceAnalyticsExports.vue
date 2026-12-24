<script setup lang="ts">
import { useRoute } from '#app'
import { computed, defineAsyncComponent, h, nextTick, ref, watch } from 'vue'
import { USkeleton } from '#components'
import { financeError, type FinanceError } from '~/lib/finance'
import { reportOrganisations } from '~/lib/finance-reports'
import { financeWorkspaceAccess, type FinanceRequest, type FinanceScope } from '~/lib/finance-routes'
import { portalCardClass } from '~/lib/tones'
import AsyncState from '~/components/molecules/AsyncState.vue'

const FinanceAnalytics = defineAsyncComponent({
  loader: () => import('~/components/templates/FinanceAnalytics.vue'),
  loadingComponent: { render: () => h(USkeleton, { class: 'h-48 w-full rounded-xl' }) },
})

const props = defineProps<{
  scope: FinanceScope
  roles: readonly string[]
  permissions: readonly string[]
  request: FinanceRequest
}>()
const route = useRoute()
const panel = ref<HTMLElement>()
const retry = ref(0)
const loading = ref(false)
const allowed = ref(false)
const failure = ref<FinanceError>()
const canLecturerFinance = computed(
  () =>
    props.scope === 'staff' &&
    financeWorkspaceAccess(props.roles, props.permissions).staff.lecturerFinance === true,
)

const hasAnalyticsAccess = computed(
  () => financeWorkspaceAccess(props.roles, props.permissions)[props.scope].analytics === true,
)
const opened = ref(route.hash === '#finance-analytics-export')

watch(
  () => route.hash,
  (hash) => {
    if (hash === '#finance-analytics-export') opened.value = true
  },
)

watch(
  [opened, hasAnalyticsAccess, () => props.scope, () => props.request, retry],
  async ([isOpen, canView], __, cleanup) => {
    if (!isOpen || !canView) {
      loading.value = false
      allowed.value = false
      failure.value = undefined
      return
    }
    let active = true
    cleanup(() => {
      active = false
    })
    loading.value = true
    allowed.value = false
    failure.value = undefined
    try {
      const access = await props.request('analytics_access')
      if (!active) return
      reportOrganisations(props.scope, false, access)
      allowed.value = true
    } catch (error) {
      if (!active) return
      const kind = financeError(error)
      if (kind !== 'denied') failure.value = kind
    } finally {
      if (active) loading.value = false
    }
  },
  { immediate: true },
)

watch(
  [allowed, () => route.hash],
  async ([ready, hash]) => {
    if (!ready || hash !== '#finance-analytics-export') return
    await nextTick()
    panel.value?.focus({ preventScroll: true })
    panel.value?.scrollIntoView?.({ block: 'start' })
  },
  { immediate: true },
)
</script>
<template>
  <UCard
    v-if="hasAnalyticsAccess"
    :class="[portalCardClass({ accent: 'yellow' }), 'rounded-2xl']"
    :ui="{ body: 'p-4' }"
  >
    <section
      id="finance-analytics-export"
      ref="panel"
      tabindex="-1"
      aria-labelledby="finance-analytics-export-title"
      class="space-y-4 focus:outline-none"
    >
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="space-y-1">
          <h2 id="finance-analytics-export-title" class="font-display text-lg font-semibold tracking-tight">
            Finanzauswertung exportieren
          </h2>
          <p class="text-sm text-muted-foreground">
            Exportiere Monatswerte und Auftragsübersichten als CSV oder JSON im selben Zeitraum wie die
            Auswertung.
          </p>
        </div>
        <UButton
          v-if="canLecturerFinance"
          color="primary"
          variant="soft"
          to="/admin/finance/analytics?view=lecturer"
          class="rounded-full ring-1 ring-inset ring-primary/25"
        >
          Abrechnung je Lehrkraft
        </UButton>
      </div>
      <UButton
        v-if="!opened"
        color="primary"
        variant="soft"
        class="rounded-full ring-1 ring-inset ring-primary/25"
        @click="opened = true"
      >
        Auswertungsexport öffnen
      </UButton>
      <AsyncState v-else-if="loading" state="loading" />
      <AsyncState v-else-if="failure" :state="failure" @retry="retry++" />
      <FinanceAnalytics
        v-else-if="allowed"
        :scope="scope"
        :learning="false"
        :allow-export="true"
        :permissions="permissions"
        :request="request"
      />
    </section>
  </UCard>
</template>
