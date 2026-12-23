<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue'
import { useHead, useRoute, useRuntimeConfig, useRouter, useState } from '#app'
import { RouterLink } from 'vue-router'
import { Bell } from 'lucide-vue-next'
import { useAcademyAuthority } from '~/composables/useAcademyAuthority'
import { useInstallation } from '~/composables/useInstallation'
import { useLocale } from '~/composables/useLocale'
import { usePortal } from '~/composables/usePortal'
import { usePortalBrand } from '~/composables/usePortalBrand'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { readAppearance } from '~/lib/account-settings'
import { shellMessages } from '~/lib/i18n'
import { navigation, editionAllows, routeTitle } from '~/lib/navigation'
import AnnouncementBanners from '~/components/templates/AnnouncementBanners.vue'
import AppShell from '~/components/organisms/AppShell.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import UserAccountMenu from '~/components/molecules/UserAccountMenu.vue'
import { hydrateTheme, resetThemeOverride, useTheme } from '~/composables/useTheme'
import { usePortalAuth } from '~/composables/usePortalAuth'
const theme = useTheme()
const { locale, hydrateLocale, resetLocaleOverride } = useLocale()
const client = usePortal()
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
const unreadNotifications = useState<number>('luminovia-unread-notifications', () => 0)
const labels = computed(() => shellMessages[locale.value])
const notificationLabel = computed(() =>
  unreadNotifications.value > 0
    ? labels.value.notificationsUnread(unreadNotifications.value)
    : labels.value.notifications,
)
let hydratedUserId = ''
let prefController: AbortController | undefined
watch(
  [authenticated, () => session.value?.user.id, () => capabilities.value?.academy],
  ([ok, userId, academy]) => {
    if (!ok || !userId) {
      prefController?.abort()
      hydratedUserId = ''
      pendingSearch.value = ''
      unreadNotifications.value = 0
      resetThemeOverride()
      resetLocaleOverride()
      return
    }
    if (!client || !session.value || academy === undefined || hydratedUserId === userId) return
    hydratedUserId = userId
    prefController?.abort()
    const ctrl = new AbortController()
    prefController = ctrl
    void readAppearance({
      client,
      session: session.value,
      permissions: permissions.value,
      signal: ctrl.signal,
      academy,
      writable: true,
    })
      .then((result) => {
        if (ctrl.signal.aborted || session.value?.user.id !== userId) return
        hydrateTheme(result.appearance.theme)
        hydrateLocale(result.appearance.language)
      })
      .catch(() => {
        /* Best effort: keep localStorage preferences when server read fails. */
      })
  },
  { immediate: true },
)
onScopeDispose(() => prefController?.abort())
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
    @navigate="(to) => void router.push(to)"
    @search="search"
    @sign-out="signOut()"
  >
    <template #user>
      <Button as-child variant="tinted" size="icon" class="relative rounded-xl [&_svg]:size-5">
        <RouterLink to="/notifications" :aria-label="notificationLabel" :title="notificationLabel">
          <Bell aria-hidden="true" />
          <span
            v-if="unreadNotifications > 0"
            aria-hidden="true"
            class="absolute -end-1 -top-1 grid h-4.5 min-w-4.5 place-items-center rounded-full bg-destructive px-1 text-[0.625rem] font-semibold leading-none text-destructive-foreground ring-2 ring-surface"
          >
            {{ unreadNotifications > 99 ? '99+' : unreadNotifications }}
          </span>
        </RouterLink>
      </Button>
      <UserAccountMenu
        :logo="brandLogo"
        :theme="theme"
        :locale="locale"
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
