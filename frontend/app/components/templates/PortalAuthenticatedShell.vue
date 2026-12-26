<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useHead, useRoute, useRuntimeConfig, useRouter, useState } from '#app'
import { academyBrandColor } from '../../../shared/branding/academy-branding-schema'
import { useAcademyAuthority } from '~/composables/useAcademyAuthority'
import { useInstallation } from '~/composables/useInstallation'
import { useLocale } from '~/composables/useLocale'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { usePortalBrand } from '~/composables/usePortalBrand'
import { useProfileAvatar } from '~/composables/useProfileAvatar'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { hydrateTheme, resetThemeOverride, useTheme } from '~/composables/useTheme'
import { useUnreadNotifications } from '~/composables/useUnreadNotifications'
import { pickText, shellMessages } from '~/lib/i18n'
import {
  editionAllows,
  footerNavigation,
  hasAdminAccess,
  hubRoutes,
  navigation,
  parentRoute,
  roleAllowsRoute,
  routeTitle,
} from '~/lib/navigation'
import type { PublicBrand, PublicLogo } from '~/lib/portal-brand'
import { hasProfileDocuments } from '~/lib/profile'
import { createScopedSessionRpc } from '~/lib/order-request'
import type { SearchItem } from '~/lib/portal-search'
import { readStorage, readStorageJson, writeStorage, writeStorageJson } from '~/lib/storage'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AppShell from '~/components/organisms/AppShell.vue'

const AcademyPublicLinks = defineAsyncComponent({
  loader: () => import('~/components/templates/AcademyPublicLinks.vue'),
  suspensible: false,
})
const AnnouncementBanners = defineAsyncComponent({
  loader: () => import('~/components/templates/AnnouncementBanners.vue'),
  suspensible: false,
})
const NotificationBellPopover = defineAsyncComponent({
  loader: () => import('~/components/organisms/NotificationBellPopover.vue'),
  suspensible: false,
})
const UserAccountMenu = defineAsyncComponent({
  loader: () => import('~/components/molecules/UserAccountMenu.vue'),
  suspensible: false,
})

const SIDEBAR_STORAGE_KEY = 'luminovia.sidebar-collapsed'
const RECENT_ROUTES_PREFIX = 'luminovia.recent-routes:'
const MAX_RECENT_ROUTES = 6
const PARTICIPANT_SEARCH_CATEGORIES = ['courses', 'chats'] as const
const publicPaths = ['/login', '/auth/callback', '/auth/password', '/help', '/support/access']
const isPublicPath = (p: string) => publicPaths.includes(p) || p === '/verify' || p.startsWith('/verify/')

const theme = useTheme()
const { locale, setLocale, hydrateLocale, resetLocaleOverride } = useLocale()
const client = usePortal()
const { authenticated, session, signOut, busy, permissions, notice: authNotice } = usePortalAuth()
const notifications = useUnreadNotifications()
notifications.startPolling()

const route = useRoute()
const router = useRouter()
const mobile = ref(false)
const collapsed = ref(false)
const sidebarUserChanged = ref(false)
const recentRoutes = shallowRef<readonly string[]>([])
const build = useRuntimeConfig().public.releaseLabel
const { name: brandName, mark: brandMark } = usePortalBrand()
const brandState = useState<{ appearance: PublicBrand | null; asset: PublicLogo | null }>('public-brand')
const { capabilities, state, refresh } = useInstallation()
const { directory } = useAcademyAuthority()
const profileAvatar = useProfileAvatar()
const path = computed(() => router.currentRoute.value.path.replace(/\/$/, '') || '/')
const {
  roles,
  loaded: rolesLoaded,
  error: rolesError,
  retry: retryRoles,
} = useSessionRoles(() => Boolean(capabilities.value && !capabilities.value.academy))
const routes = new Set(router.getRoutes().map((r) => r.path.replace(/\/:id\?$/, '')))

function readStoredSidebar(): boolean | null {
  const raw = readStorage(SIDEBAR_STORAGE_KEY)
  if (raw === '1' || raw === 'true') return true
  if (raw === '0' || raw === 'false') return false
  return null
}

function writeStoredSidebar(next: boolean) {
  writeStorage(SIDEBAR_STORAGE_KEY, next ? '1' : '0')
}

function readStoredRecents(userId: string): string[] {
  if (!userId) return []
  const parsed = readStorageJson<unknown>(RECENT_ROUTES_PREFIX + userId)
  if (!Array.isArray(parsed)) return []
  return parsed
    .filter((entry): entry is string => typeof entry === 'string' && entry.startsWith('/'))
    .slice(0, MAX_RECENT_ROUTES)
}

function recordRecentRoute(userId: string, toPath: string) {
  if (!userId) return
  const normalized = toPath.replace(/\/$/, '') || '/'
  if (isPublicPath(normalized)) return
  const next = [normalized, ...recentRoutes.value.filter((entry) => entry !== normalized)].slice(
    0,
    MAX_RECENT_ROUTES,
  )
  recentRoutes.value = next
  writeStorageJson(RECENT_ROUTES_PREFIX + userId, next)
}

function onToggleCollapsed(next: boolean) {
  sidebarUserChanged.value = true
  collapsed.value = next
  writeStoredSidebar(next)
  const activeSession = session.value
  if (!client || !authenticated.value || !activeSession || capabilities.value?.academy) return
  const controller = new AbortController()
  void import('~/lib/account-settings')
    .then(({ persistUiPreferencePatch }) =>
      persistUiPreferencePatch(
        {
          client,
          session: activeSession,
          permissions: permissions.value,
          signal: controller.signal,
          academy: false,
          writable: true,
        },
        { sidebar_collapsed: next },
      ),
    )
    .catch(() => {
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
        locale.value,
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

const footerLinks = computed(() =>
  capabilities.value ? footerNavigation(capabilities.value, routes, path.value, locale.value) : [],
)

const paletteHubRoutes = computed(() =>
  capabilities.value
    ? hubRoutes(
        capabilities.value,
        permissions.value,
        routes,
        Boolean(directory.value),
        roles.value,
        rolesLoaded.value,
        locale.value,
      )
    : [],
)

const headerParentLink = computed(() => parentRoute(path.value, groups.value, locale.value))

const title = computed(
  () =>
    routeTitle(path.value, locale.value) ??
    groups.value.flatMap((g) => g.items).find((link) => link.active)?.label ??
    footerLinks.value.find((link) => link.active)?.label ??
    brandName.value,
)
const documentTitle = computed(() => {
  const currentTitle = title.value?.trim()
  const brand = brandName.value?.trim()
  if (!currentTitle || currentTitle === brand) return brand || 'Luminovia'
  return brand ? `${currentTitle} · ${brand}` : currentTitle
})
const validatedThemeColor = computed(() => {
  const raw = capabilities.value?.academy ? brandState.value?.appearance?.theme_color : null
  const parsed = academyBrandColor.safeParse(raw)
  return parsed.success ? parsed.data.toLowerCase() : null
})
const dynamicFavicon = computed(() => {
  if (!capabilities.value?.academy) return undefined
  const pngBase64 = brandState.value?.asset?.png_base64
  if (!pngBase64 || !pngBase64.startsWith('iVBORw0KGgo')) return undefined
  return `data:image/png;base64,${pngBase64}`
})
watch(
  validatedThemeColor,
  (color) => {
    if (typeof document === 'undefined') return
    if (color) {
      document.documentElement.style.setProperty('--brand', color)
      document.documentElement.setAttribute('data-academy-branded', 'true')
    } else {
      document.documentElement.style.removeProperty('--brand')
      document.documentElement.removeAttribute('data-academy-branded')
    }
  },
  { immediate: true },
)
useHead(() => ({
  title: documentTitle.value,
  meta: validatedThemeColor.value ? [{ name: 'theme-color', content: validatedThemeColor.value }] : [],
  link: dynamicFavicon.value ? [{ rel: 'icon', type: 'image/png', href: dynamicFavicon.value }] : [],
}))
const accessible = computed(
  () =>
    capabilities.value &&
    editionAllows(capabilities.value, path.value) &&
    (isPublicPath(path.value) ||
      roleAllowsRoute(capabilities.value, permissions.value, roles.value, rolesLoaded.value, path.value)),
)
const portalSearch = computed(() => Boolean(capabilities.value && !capabilities.value.academy))
const businessRoles = ['owner', 'admin', 'management', 'client', 'lecturer', 'senior_lecturer']
const isParticipantOnly = computed(() => {
  if (hasAdminAccess(permissions.value)) return false
  if (!rolesLoaded.value || !roles.value.length) return true
  return !roles.value.some((r) => businessRoles.includes(r))
})
const rolesErrorBlocked = computed(() =>
  Boolean(
    capabilities.value &&
    !capabilities.value.academy &&
    !hasAdminAccess(permissions.value) &&
    rolesError.value &&
    !isPublicPath(path.value) &&
    !roleAllowsRoute(capabilities.value, permissions.value, ['participant'], true, path.value),
  ),
)
const canViewPersonalFiles = computed(
  () => hasAdminAccess(permissions.value) || (rolesLoaded.value && hasProfileDocuments(roles.value)),
)
const canViewPersonalContracts = computed(
  () =>
    hasAdminAccess(permissions.value) ||
    (rolesLoaded.value && roles.value.some((r) => businessRoles.includes(r))),
)
const userDisplayName = computed(() => {
  const meta = session.value?.user.user_metadata
  if (!meta || typeof meta !== 'object') return ''
  for (const key of ['display_name', 'full_name', 'name'] as const) {
    const value = meta[key]
    if (typeof value === 'string' && value.trim()) return value.trim()
  }
  return ''
})
const userEmail = computed(() => session.value?.user.email ?? '')
const userRoleLabel = computed(() => {
  if (capabilities.value?.academy && directory.value) {
    return pickText(locale.value, 'Administrator', 'Administrator')
  }
  const active = roles.value
  if (active.includes('owner')) return pickText(locale.value, 'Inhaber', 'Owner')
  if (active.includes('admin')) return pickText(locale.value, 'Administrator', 'Administrator')
  if (active.includes('management')) return pickText(locale.value, 'Management', 'Management')
  if (active.includes('senior_lecturer')) return pickText(locale.value, 'Senior Dozent', 'Senior lecturer')
  if (active.includes('lecturer')) return pickText(locale.value, 'Dozent', 'Lecturer')
  if (active.includes('client')) return pickText(locale.value, 'Unternehmen', 'Company')
  if (active.includes('participant')) return pickText(locale.value, 'Teilnehmende', 'Participant')
  if (active.includes('guest')) return pickText(locale.value, 'Gast', 'Guest')
  return ''
})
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
  if (!hasAdminAccess(permissions.value) && !rolesLoaded.value) return []
  const { cachedSearchPortal, mergeResults } = await import('~/lib/portal-search')
  const rpc = createScopedSessionRpc(client, actor, signal)
  if (isParticipantOnly.value) {
    const settled = await Promise.allSettled(
      PARTICIPANT_SEARCH_CATEGORIES.map((category) =>
        cachedSearchPortal(actor.user.id, rpc, { term, category }, null, signal),
      ),
    )
    let merged: SearchItem[] = []
    for (const entry of settled) {
      if (entry.status === 'fulfilled' && !entry.value.limited) {
        merged = mergeResults(merged, entry.value.items)
      }
    }
    return merged
  }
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
    const activeSession = session.value
    if (!client || !activeSession || academy === undefined || hydratedUserId === userId) return
    hydratedUserId = userId
    recentRoutes.value = readStoredRecents(userId)
    recordRecentRoute(userId, path.value)
    prefController?.abort()
    const ctrl = new AbortController()
    prefController = ctrl
    void import('~/lib/account-settings')
      .then(({ readAppearance }) =>
        readAppearance({
          client,
          session: activeSession,
          permissions: permissions.value,
          signal: ctrl.signal,
          academy,
          writable: true,
        }),
      )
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
  pendingSearch.value = ''
  notifications.reset()
  resetThemeOverride()
  resetLocaleOverride()
  if (typeof document !== 'undefined') {
    document.documentElement.style.removeProperty('--brand')
    document.documentElement.removeAttribute('data-academy-branded')
  }
})

function search(term: string) {
  pendingSearch.value = term
  void router.push('/search')
}
</script>
<template>
  <AppShell
    v-model:theme="theme"
    v-model:mobile-open="mobile"
    :collapsed="collapsed"
    :groups="groups"
    :footer-items="footerLinks"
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
        :avatar-url="profileAvatar.url.value"
        :display-name="userDisplayName"
        :email="userEmail"
        :role-label="userRoleLabel"
        :theme="theme"
        :locale="locale"
        :portal="portalSearch"
        :can-view-files="canViewPersonalFiles"
        :can-view-contracts="canViewPersonalContracts"
        :busy="busy"
        @update:theme="theme = $event"
        @update:locale="(next) => void setLocale(next)"
        @sign-out="signOut()"
      />
    </template>
    <AsyncState
      v-if="state !== 'ready'"
      :state="state"
      :variant="state === 'loading' ? 'cards' : 'spinner'"
      @retry="refresh"
    />
    <AsyncState v-else-if="rolesErrorBlocked && rolesError" :state="rolesError" @retry="retryRoles" />
    <AsyncState v-else-if="!accessible" state="denied" />
    <template v-else :key="session?.user.id">
      <AnnouncementBanners v-if="!capabilities?.academy" />
      <NuxtPage />
      <AcademyPublicLinks
        v-if="capabilities?.academy"
        class="mt-8 border-t border-hairline pt-4 text-muted"
      />
    </template>
  </AppShell>
</template>
