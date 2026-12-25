<script setup lang="ts">
import { useInstallation } from '~/composables/useInstallation'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { sessionRequest } from '~/lib/order-request'
import { financeWorkspaceAccess, financeRoute, type FinanceRequest } from '~/lib/finance-routes'
import { financeError, type FinanceError } from '~/lib/finance'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceNavigation from '~/components/organisms/FinanceNavigation.vue'
const FinanceLecturer = defineAsyncComponent(() => import('~/components/templates/FinanceLecturer.vue'))
const FinanceAnalytics = defineAsyncComponent(() => import('~/components/templates/FinanceAnalytics.vue'))
const FinanceAnalyticsExports = defineAsyncComponent(
  () => import('~/components/templates/FinanceAnalyticsExports.vue'),
)
const FinanceAssignmentExports = defineAsyncComponent(
  () => import('~/components/templates/FinanceAssignmentExports.vue'),
)
const FinanceLedger = defineAsyncComponent(() => import('~/components/templates/FinanceLedger.vue'))
const FinanceIncoming = defineAsyncComponent(() => import('~/components/templates/FinanceIncoming.vue'))

const installation = useInstallation()
const lms = computed(() => installation.capabilities.value?.lms === true)
const client = usePortal()
const { session, authenticated, permissions } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const retry = ref(0)
const failure = ref<FinanceError>()
const current = shallowRef<{
  roles: string[]
  route: NonNullable<ReturnType<typeof financeRoute>>
  request: FinanceRequest
}>()
const isAcademy = computed(() => installation.capabilities.value?.academy === true)
const lecturerView = computed(
  () =>
    !isAcademy.value &&
    route.query.view === 'lecturer' &&
    current.value?.route.scope === 'staff' &&
    current.value.route.section === 'analytics',
)
const section = computed(() => current.value?.route.section)
const scopeLabels = { company: 'Firmenkonto', personal: 'Mein Konto', staff: 'Verwaltung' } as const
const sectionTitles = {
  overview: 'Übersicht',
  accounting: 'Rechnungslegung',
  incoming: 'Rechnungseingang',
  exports: 'Exporte',
  analytics: 'Auswertung',
  learning: 'Lernbericht',
} as const
function retryWorkspace() {
  if (installation.state.value === 'unavailable') {
    installation.refresh()
    return
  }
  retry.value++
}
watch(
  [
    () => session.value?.user.id,
    authenticated,
    () => JSON.stringify(permissions.value),
    () => route.path,
    () => installation.state.value,
    () => installation.capabilities.value?.academy,
    retry,
  ],
  async (_, __, cleanup) => {
    current.value = undefined
    failure.value = undefined
    const auth = session.value
    if (!client || !authenticated.value || !auth) {
      failure.value = 'denied'
      return
    }
    if (installation.state.value === 'loading') return
    if (installation.state.value === 'unavailable') {
      failure.value = 'unavailable'
      return
    }
    if (installation.state.value !== 'ready' || !installation.capabilities.value) {
      failure.value = 'denied'
      return
    }
    const controller = new AbortController()
    cleanup(() => controller.abort())
    const request: FinanceRequest = (name, args = {}) =>
      sessionRequest(client, auth, name, args, controller.signal)
    try {
      const roles = z
        .array(z.string())
        .parse(await request('session_directory', { p_lookup: 'roles', user: auth.user.id }))
      if (controller.signal.aborted) return
      const target = financeRoute(route.path.replace(/\/$/, ''), roles, permissions.value, route.query.scope)
      if (!target || (installation.capabilities.value.academy && target.section !== 'learning')) {
        failure.value = 'denied'
        return
      }
      if (target.redirect) {
        await router.replace({ path: target.redirect, query: route.query, hash: route.hash })
        return
      }
      current.value = { roles, route: target, request }
    } catch (error) {
      if (!controller.signal.aborted) failure.value = financeError(error)
    }
  },
  { immediate: true, flush: 'sync' },
)
</script>
<template>
  <div v-if="current && (!isAcademy || current.route.section === 'learning')" class="space-y-5">
    <FinanceNavigation
      v-if="!isAcademy"
      :learning="lms"
      :scope="current.route.scope"
      :roles="current.roles"
      :permissions="permissions"
      :section="current.route.section"
      :lecturer-view="lecturerView"
    />
    <PageHeader
      :level="2"
      accent="yellow"
      :eyebrow="
        isAcademy && current.route.section === 'learning' ? 'Lernen' : scopeLabels[current.route.scope]
      "
      :title="
        lecturerView
          ? 'Abrechnung je Lehrkraft'
          : isAcademy && current.route.section === 'learning'
            ? 'Lernfortschritt'
            : sectionTitles[current.route.section]
      "
    >
      <template
        v-if="
          !isAcademy &&
          current.route.scope === 'staff' &&
          section === 'analytics' &&
          permissions.includes('finance.manage')
        "
        #actions
      >
        <UButton
          :to="lecturerView ? '/admin/finance/analytics' : '/admin/finance/analytics?view=lecturer'"
          color="neutral"
          variant="outline"
          trailing-icon="i-lucide-arrow-right"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
        >
          {{ lecturerView ? 'Gesamtauswertung' : 'Abrechnung je Lehrkraft' }}
        </UButton>
      </template>
    </PageHeader>
    <FinanceAssignmentExports
      v-if="
        !isAcademy &&
        section === 'exports' &&
        (current.route.scope === 'personal' ||
          (current.route.scope === 'staff' && permissions.includes('finance.manage')))
      "
      :mode="current.route.scope"
    />
    <template v-if="!isAcademy && lecturerView">
      <FinanceLecturer
        v-if="permissions.includes('finance.manage')"
        :request="current.request"
        :gross="permissions.includes('finance.gross.read')"
      />
      <AsyncState v-else state="denied" />
    </template>
    <AsyncState
      v-else-if="section === 'learning' && !lms"
      :state="installation.state.value === 'ready' ? 'denied' : installation.state.value"
      @retry="installation.refresh"
    />
    <FinanceAnalytics
      v-else-if="section === 'analytics' || section === 'learning'"
      :permissions="permissions"
      :scope="current.route.scope"
      :learning="section === 'learning'"
      :allow-export="
        section === 'learning' ||
        financeWorkspaceAccess(current.roles, permissions)[current.route.scope].exports
      "
      :request="current.request"
    />
    <FinanceIncoming v-else-if="!isAcademy && section === 'incoming'" :request="current.request" />
    <FinanceLedger
      v-else-if="!isAcademy"
      :scope="current.route.scope"
      :exports-only="section === 'exports'"
      :request="current.request"
    />
    <AsyncState v-else state="denied" />
    <FinanceAnalyticsExports
      v-if="!isAcademy && section === 'exports'"
      :scope="current.route.scope"
      :roles="current.roles"
      :permissions="permissions"
      :request="current.request"
    />
  </div>
  <AsyncState v-else :state="failure ?? 'loading'" @retry="retryWorkspace" />
</template>
