<script setup lang="ts">
import { useInstallation } from '~/composables/useInstallation'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { useRoute, useRouter } from '#app'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { sessionRequest } from '~/lib/order-request'
import { financeWorkspaceAccess, financeRoute, type FinanceRequest } from '~/lib/finance-routes'
import { financeError, type FinanceError } from '~/lib/finance'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Button from '~/components/ui/Button.vue'
import { ArrowRight } from 'lucide-vue-next'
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
const lecturerView = computed(
  () =>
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
watch(
  [
    () => session.value?.user.id,
    authenticated,
    () => JSON.stringify(permissions.value),
    () => route.path,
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
      if (!target) {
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
  <div v-if="current" class="space-y-5">
    <FinanceNavigation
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
      :eyebrow="scopeLabels[current.route.scope]"
      :title="lecturerView ? 'Abrechnung je Lehrkraft' : sectionTitles[current.route.section]"
    >
      <template
        v-if="
          current.route.scope === 'staff' && section === 'analytics' && permissions.includes('finance.manage')
        "
        #actions
      >
        <Button as-child variant="accent" shape="pill"
          ><RouterLink
            :to="lecturerView ? '/admin/finance/analytics' : '/admin/finance/analytics?view=lecturer'"
            >{{ lecturerView ? 'Gesamtauswertung' : 'Abrechnung je Lehrkraft'
            }}<ArrowRight aria-hidden="true"
          /></RouterLink>
        </Button>
      </template>
    </PageHeader>
    <FinanceAssignmentExports
      v-if="
        section === 'exports' &&
        (current.route.scope === 'personal' ||
          (current.route.scope === 'staff' && permissions.includes('finance.manage')))
      "
      :mode="current.route.scope"
    />
    <template v-if="lecturerView">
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
    <FinanceIncoming v-else-if="section === 'incoming'" :request="current.request" />
    <FinanceLedger
      v-else
      :scope="current.route.scope"
      :exports-only="section === 'exports'"
      :request="current.request"
    />
    <FinanceAnalyticsExports
      v-if="section === 'exports'"
      :scope="current.route.scope"
      :roles="current.roles"
      :permissions="permissions"
      :request="current.request"
    />
  </div>
  <AsyncState v-else :state="failure ?? 'loading'" @retry="retry++" />
</template>
