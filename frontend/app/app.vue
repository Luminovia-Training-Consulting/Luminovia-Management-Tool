<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useHead, useRoute, useRuntimeConfig, useRouter, useState } from '#app'
import { RouterLink } from 'vue-router'
import { Bell } from 'lucide-vue-next'
import { useAcademyAuthority } from '~/composables/useAcademyAuthority'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalBrand } from '~/composables/usePortalBrand'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { navigation, editionAllows, routeTitle } from '~/lib/navigation'
import AnnouncementBanners from '~/components/templates/AnnouncementBanners.vue'
import AppShell from '~/components/organisms/AppShell.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import UserAccountMenu from '~/components/molecules/UserAccountMenu.vue'
import { useTheme } from '~/composables/useTheme'
import { usePortalAuth } from '~/composables/usePortalAuth'
const theme = useTheme()
const { authenticated, session, ready, signOut, busy, permissions } = usePortalAuth()
const route = useRoute()
const mobile = ref(false)
const collapsed = ref(false)
const build = useRuntimeConfig().public.releaseLabel
const router = useRouter()
const { name: brandName, logo: brandLogo, mark: brandMark } = usePortalBrand()
const { capabilities, state, refresh } = useInstallation()
const { directory } = useAcademyAuthority()
const publicPaths = ['/login', '/auth/callback', '/auth/password', '/help', '/support/access']
const path = computed(() => router.currentRoute.value.path.replace(/\/$/, '') || '/')
const { roles, loaded: rolesLoaded } = useSessionRoles(
  () => !publicPaths.includes(path.value) && Boolean(capabilities.value && !capabilities.value.academy),
)
const routes = new Set(router.getRoutes().map((r) => r.path.replace(/\/:id\?$/, '')))
const current = computed(() => {
  if (capabilities.value?.academy && path.value === '/lms') return '/learning'
  return route.matched.at(-1)?.aliasOf?.path ?? path.value
})
const groups = computed(() =>
  capabilities.value
    ? navigation(
        capabilities.value,
        permissions.value,
        routes,
        current.value,
        Boolean(directory.value),
        roles.value,
        rolesLoaded.value,
      )
    : [],
)
const title = computed(
  () =>
    routeTitle(path.value) ??
    groups.value.flatMap((g) => g.items).find((link) => link.active)?.label ??
    brandName.value,
)
const documentTitle = computed(() => {
  const currentTitle = title.value?.trim()
  const brand = brandName.value?.trim()
  if (!currentTitle || currentTitle === brand) return brand || 'Luminovia'
  return brand ? `${currentTitle} · ${brand}` : currentTitle
})
useHead({ title: documentTitle })
const accessible = computed(() => capabilities.value && editionAllows(capabilities.value, path.value))
const portalSearch = computed(() => Boolean(capabilities.value && !capabilities.value.academy))
const pendingSearch = useState<string>('portal-header-search', () => '')
watch(authenticated, (ok) => {
  if (!ok) pendingSearch.value = ''
})
function search(term: string) {
  pendingSearch.value = term
  void router.push('/search')
}
</script>
<template>
  <NuxtPage v-if="publicPaths.includes(path)" />
  <AppShell
    v-else-if="ready && authenticated"
    v-model:theme="theme"
    v-model:collapsed="collapsed"
    v-model:mobile-open="mobile"
    :groups="groups"
    :title="title"
    :build="build"
    :brand="brandName"
    :brand-logo="brandMark"
    :search="portalSearch"
    :signing-out="busy"
    show-sign-out
    @search="search"
    @sign-out="signOut()"
  >
    <template #user>
      <Button as-child variant="tinted" size="icon" class="rounded-xl [&_svg]:size-5">
        <RouterLink to="/notifications" aria-label="Benachrichtigungen" title="Benachrichtigungen"
          ><Bell aria-hidden="true"
        /></RouterLink>
      </Button>
      <UserAccountMenu
        :logo="brandLogo"
        :theme="theme"
        :portal="portalSearch"
        :busy="busy"
        @update:theme="theme = $event"
        @sign-out="signOut()"
      />
    </template>
    <AsyncState v-if="state !== 'ready'" :state="state" @retry="refresh" />
    <AsyncState v-else-if="!accessible" state="denied" />
    <template v-else :key="session?.user.id">
      <AnnouncementBanners v-if="!capabilities?.academy" />
      <NuxtPage />
    </template>
  </AppShell>
  <AsyncState v-else state="loading" />
</template>
