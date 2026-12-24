<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import { useRouter } from '#app'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'

const PortalAuthenticatedShell = defineAsyncComponent({
  loader: () => import('~/components/templates/PortalAuthenticatedShell.vue'),
  suspensible: false,
})

const publicPaths = ['/login', '/auth/callback', '/auth/password', '/help', '/support/access']
const router = useRouter()
const { authenticated, ready } = usePortalAuth()
const path = computed(() => router.currentRoute.value.path.replace(/\/$/, '') || '/')
const standalonePage = computed(
  () => publicPaths.includes(path.value) && !(path.value === '/auth/password' && authenticated.value),
)
</script>
<template>
  <NuxtPage v-if="standalonePage" />
  <PortalAuthenticatedShell v-else-if="ready && authenticated" />
  <div v-else class="flex min-h-dvh items-center justify-center bg-canvas p-6">
    <AsyncState state="loading" variant="cards" />
  </div>
</template>
