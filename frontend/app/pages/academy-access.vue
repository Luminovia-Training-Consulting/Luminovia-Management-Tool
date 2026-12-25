<script setup lang="ts">
import { useRuntimeConfig } from '#imports'
import { computed, defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
definePageMeta({ path: '/support/access' })
const Workspace = defineAsyncComponent(() => import('~/components/templates/AcademyAccessWorkspace.vue'))
const cfg = useRuntimeConfig().public
const academy = ['customer-managed', 'customer-self-hosted'].includes(cfg.installationEdition)
const { authenticated, supportSession } = usePortalAuth()
const { capabilities, state, refresh } = useInstallation()
const access = computed(() => {
  if (!academy || !cfg.installationId) return 'denied'
  if (supportSession.value) return 'allowed'
  if (!authenticated.value || state.value === 'denied') return 'denied'
  return state.value === 'ready' ? (capabilities.value?.academy ? 'allowed' : 'denied') : state.value
})
useHead({ title: academy && cfg.installationId ? 'Befristeter Supportzugriff' : 'Kein Zugriff' })
</script>
<template>
  <Workspace v-if="access === 'allowed'" />
  <main v-else class="mx-auto p-4 md:p-8"><AsyncState :state="access" @retry="refresh" /></main>
</template>
