<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AccountDelivery from '~/components/templates/AccountDelivery.vue'
import AccountPanel from '~/components/templates/AccountPanel.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { authenticatorAvailable, type SettingsContext } from '~/lib/account-settings'

const AccountAuthenticator = defineAsyncComponent(
  () => import('~/components/templates/AccountAuthenticator.vue'),
)
const AccountLayout = defineAsyncComponent(() => import('~/components/templates/AccountLayout.vue'))
const AccountPush = defineAsyncComponent(() => import('~/components/templates/AccountPush.vue'))
const AccountRetention = defineAsyncComponent(() => import('~/components/templates/AccountRetention.vue'))

const client = usePortal()
const { session, permissions } = usePortalAuth()
const { capabilities } = useInstallation()
const ctx = shallowRef<SettingsContext>()
const revision = ref(0)
const factorCount = ref<number>()
const authenticatorEnabled = ref(false)
const activeTab = ref('account')

const tabItems = computed<TabsItem[]>(() => {
  const active = ctx.value
  if (!active) return []
  return [
    { value: 'account', slot: 'account', label: 'Konto' },
    ...(active.writable && authenticatorEnabled.value
      ? [{ value: 'security', slot: 'security', label: 'Sicherheit' }]
      : []),
    ...(!active.academy ? [{ value: 'appearance', slot: 'appearance', label: 'Darstellung' }] : []),
    { value: 'notifications', slot: 'notifications', label: 'Benachrichtigungen' },
    ...(!active.academy && active.permissions.includes('users.manage')
      ? [{ value: 'retention', slot: 'retention', label: 'Aufbewahrung' }]
      : []),
  ]
})

watch(
  tabItems,
  (items) => {
    if (items.length && !items.some((item) => String(item.value ?? '') === activeTab.value)) {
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
      @update:model-value="activeTab = String($event)"
    >
      <template #account>
        <AccountPanel :ctx="ctx" :factor-count="factorCount" />
      </template>
      <template #security>
        <AccountAuthenticator
          v-if="ctx.writable && authenticatorEnabled"
          :ctx="ctx"
          @factors-changed="factorCount = $event"
        />
      </template>
      <template #appearance>
        <AccountLayout v-if="!ctx.academy" :ctx="ctx" />
      </template>
      <template #notifications>
        <div class="grid gap-5">
          <AccountDelivery :ctx="ctx" />
          <AccountPush v-if="!ctx.academy" :ctx="ctx" />
        </div>
      </template>
      <template #retention>
        <AccountRetention v-if="!ctx.academy && ctx.permissions.includes('users.manage')" :ctx="ctx" />
      </template>
    </UTabs>
  </section>
</template>
