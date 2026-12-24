<script setup lang="ts">
import { useRoute } from '#app'
import { computed, defineAsyncComponent, nextTick, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { financeError, type FinanceError } from '~/lib/finance'
import { reportOrganisations } from '~/lib/finance-reports'
import { financeWorkspaceAccess, type FinanceRequest, type FinanceScope } from '~/lib/finance-routes'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Skeleton from '~/components/ui/Skeleton.vue'

const FinanceAnalytics = defineAsyncComponent({
  loader: () => import('~/components/templates/FinanceAnalytics.vue'),
  loadingComponent: Skeleton,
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
  <Card v-if="hasAnalyticsAccess" accent="yellow" class="rounded-2xl p-4">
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
        <Button v-if="canLecturerFinance" variant="tinted" shape="pill" as-child>
          <RouterLink to="/admin/finance/analytics?view=lecturer">Abrechnung je Lehrkraft</RouterLink>
        </Button>
      </div>
      <Button v-if="!opened" variant="tinted" shape="pill" @click="opened = true"
        >Auswertungsexport öffnen</Button
      >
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
  </Card>
</template>
