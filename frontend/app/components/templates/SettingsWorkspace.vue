<script setup lang="ts">
import { UserRound } from 'lucide-vue-next'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AccountDelivery from '~/components/templates/AccountDelivery.vue'
import AccountPanel from '~/components/templates/AccountPanel.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Tabs, { type TabItem } from '~/components/ui/Tabs.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { SettingsContext } from '~/lib/account-settings'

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
const activeTab = ref('account')

const tabItems = computed<readonly TabItem[]>(() => {
  const active = ctx.value
  if (!active) return []
  return [
    { value: 'account', label: 'Konto' },
    ...(active.writable ? [{ value: 'security', label: 'Sicherheit' }] : []),
    ...(!active.academy ? [{ value: 'appearance', label: 'Darstellung' }] : []),
    { value: 'notifications', label: 'Benachrichtigungen' },
    ...(!active.academy && active.permissions.includes('users.manage')
      ? [{ value: 'retention', label: 'Aufbewahrung' }]
      : []),
  ]
})

watch(
  tabItems,
  (items) => {
    if (items.length && !items.some((item) => item.value === activeTab.value)) {
      activeTab.value = items[0]!.value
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
    if (!actor || !client || academy === undefined || writable === undefined) return
    const controller = new AbortController()
    cleanup(() => controller.abort())
    revision.value++
    ctx.value = {
      client,
      session: actor,
      signal: controller.signal,
      permissions: permissions.value,
      academy,
      writable,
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
        <Button variant="outline" shape="pill" as-child>
          <NuxtLink to="/profile"><UserRound aria-hidden="true" />Mein Profil</NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <Alert v-if="!ctx.writable" tone="info">Die Einstellungen sind momentan schreibgeschützt.</Alert>
    <Tabs v-model="activeTab" :items="tabItems" label="Einstellungsbereiche" content-class="grid gap-5 pt-2">
      <template #account>
        <AccountPanel :ctx="ctx" :factor-count="factorCount" />
      </template>
      <template #security>
        <AccountAuthenticator v-if="ctx.writable" :ctx="ctx" @factors-changed="factorCount = $event" />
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
    </Tabs>
  </section>
</template>
