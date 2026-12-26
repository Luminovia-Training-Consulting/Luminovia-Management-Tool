<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { useRoute, useRouter } from '#imports'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AccountDelivery from '~/components/templates/AccountDelivery.vue'
import AccountPanel from '~/components/templates/AccountPanel.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { authenticatorAvailable, type SettingsContext } from '~/lib/account-settings'
import { dashboardScope } from '~/lib/dashboard'
import { hasAdminAccess } from '~/lib/navigation'
import { hasProfileDocuments } from '~/lib/profile'

const AccountAuthenticator = defineAsyncComponent(
  () => import('~/components/templates/AccountAuthenticator.vue'),
)
const AccountLayout = defineAsyncComponent(() => import('~/components/templates/AccountLayout.vue'))
const AccountPush = defineAsyncComponent(() => import('~/components/templates/AccountPush.vue'))
const AccountRetention = defineAsyncComponent(() => import('~/components/templates/AccountRetention.vue'))
const AccountSecuritySessions = defineAsyncComponent(
  () => import('~/components/templates/AccountSecuritySessions.vue'),
)

const SETTINGS_TABS = new Set(['account', 'security', 'appearance', 'notifications', 'retention'])
const route = useRoute()
const router = useRouter()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const { capabilities } = useInstallation()
const { roles, loaded: rolesLoaded } = useSessionRoles(() =>
  Boolean(capabilities.value && !capabilities.value.academy),
)
const isOperational = computed(
  () => hasAdminAccess(permissions.value) || (rolesLoaded.value && hasProfileDocuments(roles.value)),
)
const isAdminOrOwner = computed(
  () => rolesLoaded.value && roles.value.some((role) => role === 'admin' || role === 'owner'),
)
const appearanceScope = computed(() => {
  if (!rolesLoaded.value) {
    return { teaching: false, followups: permissions.value.includes('jobs.manage') }
  }
  const scope = dashboardScope(roles.value, permissions.value.includes('jobs.manage'))
  return { teaching: scope.teaching, followups: scope.company || scope.manage }
})
const ctx = shallowRef<SettingsContext>()
const revision = ref(0)
const factorCount = ref<number>()
const authenticatorEnabled = ref(false)
const requestedTab = computed(() => {
  const raw = route.query.tab
  if (typeof raw === 'string' && SETTINGS_TABS.has(raw)) return raw
  if (route.path.replace(/\/$/, '') === '/security') return 'security'
  return undefined
})
const userSelectedTab = ref(false)
const activeTab = ref(requestedTab.value ?? 'account')

const canManageRetention = computed(() =>
  Boolean(
    ctx.value && !ctx.value.academy && ctx.value.permissions.includes('users.manage') && isAdminOrOwner.value,
  ),
)

const tabItems = computed<TabsItem[]>(() => {
  const active = ctx.value
  if (!active) return []
  return [
    { value: 'account', slot: 'account', label: 'Konto' },
    ...(active.writable ? [{ value: 'security', slot: 'security', label: 'Sicherheit' }] : []),
    ...(!active.academy && isOperational.value
      ? [{ value: 'appearance', slot: 'appearance', label: 'Darstellung' }]
      : []),
    ...(active.academy || isOperational.value
      ? [{ value: 'notifications', slot: 'notifications', label: 'Benachrichtigungen' }]
      : []),
    ...(canManageRetention.value ? [{ value: 'retention', slot: 'retention', label: 'Aufbewahrung' }] : []),
  ]
})

function onTabChange(raw: unknown) {
  const next = String(raw ?? 'account')
  userSelectedTab.value = true
  activeTab.value = next
  const desired = next === 'account' ? undefined : next
  if (route.query.tab !== desired) {
    void router.replace({ query: { ...route.query, tab: desired } })
  }
}

watch(requestedTab, (next) => {
  userSelectedTab.value = false
  if (next && tabItems.value.some((item) => String(item.value ?? '') === next)) {
    activeTab.value = next
  }
})

watch(
  tabItems,
  (items) => {
    if (!items.length) return
    const target = !userSelectedTab.value ? requestedTab.value : undefined
    if (target && items.some((item) => String(item.value ?? '') === target)) {
      activeTab.value = target
      return
    }
    if (!items.some((item) => String(item.value ?? '') === activeTab.value)) {
      activeTab.value = String(items[0]!.value ?? 'account')
    }
  },
  { immediate: true },
)

watch(
  [
    () => session.value?.user.id,
    () => permissions.value.join(','),
    () => capabilities.value?.academy,
    () => capabilities.value?.writable,
  ],
  ([, , academy, writable], _, cleanup) => {
    const actor = session.value
    ctx.value = undefined
    factorCount.value = undefined
    authenticatorEnabled.value = false
    if (!actor || !client || academy === undefined || writable === undefined) return
    const controller = new AbortController()
    cleanup(() => controller.abort())
    revision.value++
    const nextCtx: SettingsContext = {
      client,
      session: actor,
      signal: controller.signal,
      permissions: permissions.value,
      academy,
      writable,
    }
    ctx.value = nextCtx
    if (writable) {
      void authenticatorAvailable(nextCtx)
        .then((available) => {
          if (!controller.signal.aborted && ctx.value === nextCtx) {
            authenticatorEnabled.value = available
          }
        })
        .catch(() => {
          if (!controller.signal.aborted && ctx.value === nextCtx) {
            authenticatorEnabled.value = false
          }
        })
    }
  },
  { immediate: true, flush: 'sync' },
)
</script>
<template>
  <AsyncState v-if="!ctx" :state="session && client ? 'loading' : 'denied'" />
  <section v-else :key="revision" class="mx-auto grid w-full max-w-5xl min-w-0 gap-5">
    <PageHeader
      accent="lilac"
      :level="2"
      eyebrow="Einstellungen"
      title="Konto & Darstellung"
      description="Konto, Darstellung, Sicherheit, Übersicht und Benachrichtigungen anpassen."
    >
      <template v-if="!ctx.academy" #actions>
        <UButton
          to="/profile"
          color="neutral"
          variant="outline"
          icon="i-lucide-user-round"
          class="rounded-full"
        >
          Mein Profil
        </UButton>
      </template>
    </PageHeader>
    <UAlert
      v-if="!ctx.writable"
      color="info"
      variant="subtle"
      role="status"
      description="Die Einstellungen sind momentan schreibgeschützt."
    />
    <UTabs
      :model-value="activeTab"
      :items="tabItems"
      aria-label="Einstellungsbereiche"
      class="w-full min-w-0"
      :ui="{ content: 'grid gap-5 pt-2' }"
      @update:model-value="onTabChange"
    >
      <template #account>
        <AccountPanel :ctx="ctx" :factor-count="factorCount" />
      </template>
      <template #security>
        <div v-if="ctx.writable" class="grid gap-5">
          <AccountAuthenticator
            v-if="authenticatorEnabled"
            :ctx="ctx"
            @factors-changed="factorCount = $event"
          />
          <AccountSecuritySessions :ctx="ctx" />
        </div>
      </template>
      <template #appearance>
        <AccountLayout
          v-if="!ctx.academy && isOperational"
          :ctx="ctx"
          :show-teaching-day="appearanceScope.teaching"
          :show-followups="appearanceScope.followups"
        />
      </template>
      <template #notifications>
        <div v-if="ctx.academy || isOperational" class="grid gap-5">
          <AccountDelivery :ctx="ctx" />
          <AccountPush v-if="!ctx.academy" :ctx="ctx" />
        </div>
      </template>
      <template #retention>
        <AccountRetention v-if="canManageRetention" :ctx="ctx" />
      </template>
    </UTabs>
  </section>
</template>
