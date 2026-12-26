<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import { useRouter } from '#app'
import { useUiLocale } from '~/composables/useUiLocale'
import { usePortalAuth } from '~/composables/usePortalAuth'

const PortalAuthenticatedShell = defineAsyncComponent({
  loader: () => import('~/components/templates/PortalAuthenticatedShell.vue'),
  suspensible: false,
})

const publicPaths = ['/login', '/auth/callback', '/auth/password', '/help', '/support/access']
const isPublicPath = (p: string) => publicPaths.includes(p) || p === '/verify' || p.startsWith('/verify/')
const router = useRouter()
const { authenticated, ready } = usePortalAuth()
const { uiLocale, term } = useUiLocale()
const path = computed(() => router.currentRoute.value.path.replace(/\/$/, '') || '/')
const standalonePage = computed(
  () =>
    isPublicPath(path.value) &&
    !((path.value === '/auth/password' || path.value === '/help') && authenticated.value),
)
</script>
<template>
  <UApp :locale="uiLocale">
    <Transition name="portal-page" mode="out-in">
      <div v-if="standalonePage" :key="path === '/auth/callback' ? '/login' : path" class="min-w-0">
        <NuxtPage />
      </div>
      <PortalAuthenticatedShell v-else-if="ready && authenticated" key="shell" />
      <div v-else key="boot" class="flex min-h-dvh items-center justify-center bg-canvas p-6">
        <div
          role="status"
          aria-busy="true"
          class="grid w-full max-w-5xl min-w-0 gap-4 sm:grid-cols-2 lg:grid-cols-3"
        >
          <span class="sr-only">{{ term('loading') }}</span>
          <div
            v-for="index in 3"
            :key="index"
            class="min-w-0 space-y-3 rounded-2xl border border-hairline bg-card p-5"
          >
            <USkeleton class="h-3 w-20" />
            <USkeleton class="h-5 w-3/4" />
            <USkeleton class="h-3.5 w-full" />
            <USkeleton class="h-3.5 w-2/3" />
            <div class="flex gap-2 pt-1">
              <USkeleton class="h-6 w-16 rounded-full" />
              <USkeleton class="h-6 w-20 rounded-full" />
            </div>
          </div>
        </div>
      </div>
    </Transition>
  </UApp>
</template>
