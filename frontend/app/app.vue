<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useHead, useRoute, useRuntimeConfig, useRouter, useState } from '#app'
import { useAcademyAuthority } from '~/composables/useAcademyAuthority'
import { useInstallation } from '~/composables/useInstallation'
import { useLocale } from '~/composables/useLocale'
import { usePortal } from '~/composables/usePortal'
import { usePortalBrand } from '~/composables/usePortalBrand'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { useUnreadNotifications } from '~/composables/useUnreadNotifications'
import { persistUiPreferencePatch, readAppearance } from '~/lib/account-settings'
import { shellMessages } from '~/lib/i18n'
import { editionAllows, hubRoutes, navigation, parentRoute, routeTitle } from '~/lib/navigation'
import { createScopedSessionRpc } from '~/lib/order-request'
import { cachedSearchPortal, type SearchItem } from '~/lib/portal-search'
import AnnouncementBanners from '~/components/templates/AnnouncementBanners.vue'
import AppShell from '~/components/organisms/AppShell.vue'
import NotificationBellPopover from '~/components/organisms/NotificationBellPopover.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import UserAccountMenu from '~/components/molecules/UserAccountMenu.vue'
import { hydrateTheme, resetThemeOverride, useTheme } from '~/composables/useTheme'
import { usePortalAuth } from '~/composables/usePortalAuth'

const SIDEBAR_STORAGE_KEY = 'luminovia.sidebar-collapsed'
const RECENT_ROUTES_PREFIX = 'luminovia.recent-routes:'
const MAX_RECENT_ROUTES = 6

const theme = useTheme()
const { locale, setLocale, hydrateLocale, resetLocaleOverride } = useLocale()
const client = usePortal()
const { authenticated, session, ready, signOut, busy, permissions, notice: authNotice } = usePortalAuth()
const notifications = useUnreadNotifications()
notifications.startPolling()

const route = useRoute()
const mobile = ref(false)
const collapsed = ref(false)
const sidebarUserChanged = ref(false)
const recentRoutes = shallowRef<readonly string[]>([])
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

function readStoredSidebar(): boolean | null {
  if (typeof window === 'undefined') return null
  try {
    const raw = window.localStorage.getItem(SIDEBAR_STORAGE_KEY)
    if (raw === '1' || raw === 'true') return true
    if (raw === '0' || raw === 'false') return false
    return null
  } catch {
    return null
  }
}

function writeStoredSidebar(next: boolean) {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(SIDEBAR_STORAGE_KEY, next ? '1' : '0')
  } catch {
    /* Ignore storage quota or private-mode restrictions. */
  }
}

function readStoredRecents(userId: string): string[] {
  if (!userId || typeof window === 'undefined') return []
  try {
    const raw = window.localStorage.getItem(RECENT_ROUTES_PREFIX + userId)
    if (!raw) return []
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    return parsed
      .filter((entry): entry is string => typeof entry === 'string' && entry.startsWith('/'))
      .slice(0, MAX_RECENT_ROUTES)
  } catch {
    return []
  }
}

function recordRecentRoute(userId: string, toPath: string) {
  if (!userId) return
  const normalized = toPath.replace(/\/$/, '') || '/'
  if (publicPaths.includes(normalized)) return
  const next = [normalized, ...recentRoutes.value.filter((entry) => entry !== normalized)].slice(
    0,
    MAX_RECENT_ROUTES,
  )
  recentRoutes.value = next
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(RECENT_ROUTES_PREFIX + userId, JSON.stringify(next))
  } catch {
    /* Ignore storage quota or private-mode restrictions. */
  }
}

function onToggleCollapsed(next: boolean) {
  sidebarUserChanged.value = true
  collapsed.value = next
  writeStoredSidebar(next)
  if (!client || !authenticated.value || !session.value || capabilities.value?.academy) return
  const controller = new AbortController()
  void persistUiPreferencePatch(
    {
      client,
      session: session.value,
      permissions: permissions.value,
      signal: controller.signal,
      academy: false,
      writable: true,
    },
    { sidebar_collapsed: next },
  ).catch(() => {
    /* Best effort: localStorage already retains the collapsed state. */
  })
}

const navFor = (targetPath: string) =>
  capabilities.value
    ? navigation(
        capabilities.value,
        permissions.value,
        routes,
        targetPath,
        Boolean(directory.value),
        roles.value,
        rolesLoaded.value,
      )
    : []

const groups = computed(() => {
  if (!capabilities.value) return []
  const raw = path.value
  if (capabilities.value.academy && raw === '/lms') return navFor('/learning')
  const direct = navFor(raw)
  // Keep /admin/finance (and any exact nav route) highlighted instead of collapsing via aliasOf to /finance.
  const matchesNavItem =
    raw === '/admin/finance' || direct.some((g) => g.items.some((item) => item.to === raw))
  const alias = route.matched.at(-1)?.aliasOf?.path
  if (matchesNavItem || !alias || alias === raw) return direct
  return navFor(alias)
})

const paletteHubRoutes = computed(() =>
  capabilities.value
    ? hubRoutes(
        capabilities.value,
        permissions.value,
        routes,
        Boolean(directory.value),
        roles.value,
        rolesLoaded.value,
      )
    : [],
)

const headerParentLink = computed(() => parentRoute(path.value, groups.value))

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
const labels = computed(() => shellMessages[locale.value])
const notificationLabel = computed(() =>
  notifications.unreadCount.value > 0
    ? labels.value.notificationsUnread(notifications.unreadCount.value)
    : labels.value.notifications,
)

async function searchLive(term: string, signal: AbortSignal): Promise<readonly SearchItem[]> {
  const actor = session.value
  if (!client || !actor || !portalSearch.value) return []
  const rpc = createScopedSessionRpc(client, actor, signal)
  const page = await cachedSearchPortal(actor.user.id, rpc, { term, category: '' }, null, signal)
  return page.items
}

let hydratedUserId = ''
let prefController: AbortController | undefined
watch(
  [authenticated, () => session.value?.user.id, () => capabilities.value?.academy],
  ([ok, userId, academy]) => {
    if (!ok || !userId) {
      prefController?.abort()
      hydratedUserId = ''
      pendingSearch.value = ''
      recentRoutes.value = []
      sidebarUserChanged.value = false
      notifications.reset()
      resetThemeOverride()
      resetLocaleOverride()
      return
    }
    if (!client || !session.value || academy === undefined || hydratedUserId === userId) return
    hydratedUserId = userId
    recentRoutes.value = readStoredRecents(userId)
    recordRecentRoute(userId, path.value)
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
        if (
          'sidebar_collapsed' in result.appearance &&
          typeof result.appearance.sidebar_collapsed === 'boolean' &&
          !sidebarUserChanged.value &&
          readStoredSidebar() === null
        ) {
          collapsed.value = result.appearance.sidebar_collapsed
          writeStoredSidebar(result.appearance.sidebar_collapsed)
        }
      })
      .catch(() => {
        /* Best effort: keep localStorage preferences when server read fails. */
      })
  },
  { immediate: true },
)

const stopAfterEach = router.afterEach((to) => {
  const userId = session.value?.user.id
  if (authenticated.value && userId) recordRecentRoute(userId, to.path)
})

onMounted(() => {
  const storedCollapsed = readStoredSidebar()
  if (storedCollapsed !== null && !sidebarUserChanged.value) collapsed.value = storedCollapsed
})

onScopeDispose(() => {
  prefController?.abort()
  stopAfterEach()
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
    v-model:mobile-open="mobile"
    :collapsed="collapsed"
    :groups="groups"
    :hub-routes="paletteHubRoutes"
    :recent-routes="recentRoutes"
    :title="title"
    :parent-link="headerParentLink"
    :current-path="route.fullPath"
    :build="build"
    :brand="brandName"
    :brand-logo="brandMark"
    :locale="locale"
    :search="portalSearch"
    :search-live="portalSearch ? searchLive : undefined"
    :auth-notice="authNotice"
    :signing-out="busy"
    show-sign-out
    @update:collapsed="onToggleCollapsed"
    @update:locale="(next) => void setLocale(next)"
    @navigate="(to) => void router.push(to)"
    @search="search"
    @sign-out="signOut()"
  >
    <template #user>
      <NotificationBellPopover
        :unread-count="notifications.unreadCount.value"
        :items="notifications.items.value"
        :unread-only="notifications.unreadOnly.value"
        :quiet-active="notifications.quietActive.value"
        :attention-count="notifications.attentionCount.value"
        :loading="notifications.loading.value"
        :busy="notifications.busy.value"
        :locale="locale"
        :label="notificationLabel"
        @open="void notifications.refresh()"
        @toggle-unread="void notifications.toggleUnreadFilter()"
        @mark-read="(id, read) => void notifications.markRead(id, read)"
        @mark-all-read="void notifications.markAllRead()"
      />
      <UserAccountMenu
        :logo="brandLogo"
        :theme="theme"
        :locale="locale"
        :portal="portalSearch"
        :busy="busy"
        @update:theme="theme = $event"
        @update:locale="(next) => void setLocale(next)"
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
