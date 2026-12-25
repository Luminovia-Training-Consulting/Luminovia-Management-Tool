<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  nextTick,
  onBeforeUnmount,
  onMounted,
  onUnmounted,
  ref,
  watch,
} from 'vue'
import { RouterLink } from 'vue-router'
import ShellNavigation from '~/components/organisms/ShellNavigation.vue'
import type { NavigationGroupData, NavigationItem } from '~/components/molecules/NavigationGroup.vue'
import HeaderSearch from '~/components/molecules/HeaderSearch.vue'
import { pickText, type AppLocale } from '~/lib/i18n'
import type { HubRouteEntry } from '~/lib/navigation'
import type { SearchItem } from '~/lib/portal-search'
import { cn } from '~/lib/utils'

const CommandPalette = defineAsyncComponent(() => import('~/components/molecules/CommandPalette.vue'))
const ShortcutsDialog = defineAsyncComponent(() => import('~/components/organisms/ShortcutsDialog.vue'))

type Theme = 'light' | 'dark' | 'system'
const props = withDefaults(
  defineProps<{
    groups: readonly NavigationGroupData[]
    footerItems?: readonly NavigationItem[]
    hubRoutes?: readonly HubRouteEntry[]
    recentRoutes?: readonly string[]
    title: string
    parentLink?: { to: string; label: string } | null
    build: string | number
    brand?: string
    /** Logo shown next to the brand name; defaults to the static Luminovia mark. */
    brandLogo?: string
    collapsed?: boolean
    mobileOpen?: boolean
    theme?: Theme
    locale?: AppLocale
    /** Target of the header home button. */
    homeTo?: string
    /** Current route full path supplied by the root layout to close the mobile drawer on commit. */
    currentPath?: string
    /** Show the global "Im Portal suchen" bar on desktop. */
    search?: boolean
    /** Show an Abmelden action in the navigation footer (especially mobile drawer). */
    showSignOut?: boolean
    signingOut?: boolean
    authNotice?: string
    searchLive?: (term: string, signal: AbortSignal) => Promise<readonly SearchItem[]>
  }>(),
  {
    footerItems: () => [],
    hubRoutes: () => [],
    recentRoutes: () => [],
    parentLink: null,
    brand: 'Luminovia',
    brandLogo: '/brand/luminovia-logo-mark-160.webp',
    collapsed: false,
    mobileOpen: false,
    theme: 'system',
    locale: 'de',
    homeTo: '/',
    currentPath: '',
    search: false,
    showSignOut: false,
    signingOut: false,
    authNotice: '',
  },
)
const emit = defineEmits<{
  'update:collapsed': [value: boolean]
  'update:mobileOpen': [value: boolean]
  'update:theme': [value: Theme]
  'update:locale': [value: AppLocale]
  navigate: [to: string]
  search: [term: string]
  signOut: []
}>()

const shellRoot = ref<HTMLElement>()
const headerEl = ref<HTMLElement>()
const main = ref<HTMLElement>()
const paletteOpen = ref(false)
const paletteLoaded = ref(false)
const shortcutsOpen = ref(false)
const shortcutsLoaded = ref(false)
const isOnline = ref(true)
const reconnected = ref(false)
let reconnectTimer: ReturnType<typeof setTimeout> | undefined
let headerObserver: ResizeObserver | undefined

function syncHeaderHeight() {
  const root = shellRoot.value
  const el = headerEl.value
  if (!root || !el) return
  const height = Math.ceil(el.getBoundingClientRect().height)
  if (height > 0) root.style.setProperty('--shell-header-h', `${height}px`)
}

watch(
  () => [props.title, props.parentLink?.to, props.parentLink?.label, props.currentPath],
  () => {
    void nextTick(syncHeaderHeight)
  },
)

watch(
  paletteOpen,
  (open) => {
    if (open) {
      paletteLoaded.value = true
      shortcutsOpen.value = false
    }
  },
  { flush: 'sync' },
)
const navigation = computed(() => ({
  groups: props.groups,
  footerItems: props.footerItems,
  build: props.build,
  locale: props.locale,
  showSignOut: props.showSignOut,
  signingOut: props.signingOut,
}))

const bottomNavPriority = [
  '/',
  '/learning',
  '/calendar',
  '/timetable',
  '/courses',
  '/jobs',
  '/lms',
  '/communication',
  '/analytics/learning',
  '/finance',
  '/client/finance',
  '/admin/finance',
  '/settings',
] as const

const bottomNavShortLabels: Record<string, readonly [string, string]> = {
  '/': ['Start', 'Home'],
  '/learning': ['Kurse', 'Courses'],
  '/calendar': ['Kalender', 'Calendar'],
  '/timetable': ['Plan', 'Schedule'],
  '/courses': ['Kurse', 'Courses'],
  '/jobs': ['Jobs', 'Jobs'],
  '/lms': ['Lernen', 'Learn'],
  '/communication': ['Chats', 'Chats'],
  '/analytics/learning': ['Fortschritt', 'Progress'],
  '/finance': ['Finanzen', 'Finance'],
  '/client/finance': ['Finanzen', 'Finance'],
  '/admin/finance': ['Finanzen', 'Finance'],
  '/settings': ['Konto', 'Account'],
}

const mobileBottomItems = computed<readonly (NavigationItem & { shortLabel: string })[]>(() => {
  const byPath = new Map<string, NavigationItem>()
  for (const group of props.groups) {
    for (const item of group.items) byPath.set(item.to, item)
  }
  const picked: (NavigationItem & { shortLabel: string })[] = []
  for (const candidate of bottomNavPriority) {
    const match = byPath.get(candidate)
    if (match) {
      const pair = bottomNavShortLabels[match.to]
      picked.push({
        ...match,
        shortLabel: pair ? pickText(props.locale, pair[0], pair[1]) : match.label,
      })
    }
    if (picked.length >= 5) break
  }
  if (!picked.length) {
    for (const item of byPath.values()) {
      picked.push({ ...item, shortLabel: item.label })
      if (picked.length >= 4) break
    }
  }
  return picked
})

const chordTargets = computed<Record<string, string>>(() => {
  const allowed = new Set([
    ...props.groups.flatMap((group) => group.items.map((item) => item.to)),
    ...props.hubRoutes.map((hub) => hub.to),
    ...props.footerItems.map((item) => item.to),
  ])
  const targets: Record<string, string> = {}
  if (props.homeTo && (props.groups.length > 0 || allowed.has(props.homeTo))) targets.o = props.homeTo
  if (allowed.has('/courses')) targets.c = '/courses'
  else if (allowed.has('/learning')) targets.c = '/learning'
  if (allowed.has('/calendar')) targets.k = '/calendar'
  else if (allowed.has('/timetable')) targets.k = '/timetable'
  if (allowed.has('/jobs')) targets.j = '/jobs'
  if (allowed.has('/chat') || allowed.has('/communication')) targets.m = '/chat'
  if (allowed.has('/finance')) targets.f = '/finance'
  else if (allowed.has('/admin/finance')) targets.f = '/admin/finance'
  else if (allowed.has('/client/finance')) targets.f = '/client/finance'
  if (props.groups.length > 0) targets.n = '/notifications'
  if (allowed.has('/settings')) targets.s = '/settings'
  if (allowed.has('/profile')) targets.p = '/profile'
  return targets
})
let followedLink = false
let awaitingGo = false
let chordTimer: ReturnType<typeof setTimeout> | undefined

function clearChord() {
  awaitingGo = false
  if (chordTimer !== undefined) {
    clearTimeout(chordTimer)
    chordTimer = undefined
  }
}

function toggleShortcuts() {
  shortcutsLoaded.value = true
  shortcutsOpen.value = !shortcutsOpen.value
}

function openShortcutsFromPalette() {
  paletteOpen.value = false
  void nextTick(() => {
    shortcutsLoaded.value = true
    shortcutsOpen.value = true
  })
}

function openPaletteFromDrawer() {
  emit('update:mobileOpen', false)
  void nextTick(() => {
    shortcutsOpen.value = false
    paletteOpen.value = true
  })
}

function toggleSidebar() {
  emit('update:collapsed', !props.collapsed)
}

function isEditableTarget(target: EventTarget | null): boolean {
  const element = target instanceof HTMLElement ? target : null
  if (!element) return false
  if (element.isContentEditable) return true
  return element.tagName === 'INPUT' || element.tagName === 'TEXTAREA' || element.tagName === 'SELECT'
}

function hasOpenOverlay(): boolean {
  if (typeof document === 'undefined') return false
  return Boolean(
    document.querySelector('[role="dialog"], [role="alertdialog"], dialog[open], [aria-modal="true"]'),
  )
}

/** Used when RouterLink already performs the route transition (avoids duplicate router.push). */
function onFollow(to?: string) {
  clearChord()
  followedLink = !!props.mobileOpen
  const currentPathname = props.currentPath.split(/[?#]/, 1)[0] || '/'
  if (props.mobileOpen && (!to || to === currentPathname)) emit('update:mobileOpen', false)
}

watch(
  () => props.currentPath,
  () => {
    if (props.mobileOpen) {
      followedLink = true
      emit('update:mobileOpen', false)
    }
  },
)

function navigate(to: string) {
  onFollow(to)
  emit('navigate', to)
}

function handleOffline() {
  if (reconnectTimer !== undefined) {
    clearTimeout(reconnectTimer)
    reconnectTimer = undefined
  }
  reconnected.value = false
  isOnline.value = false
}

function handleOnline() {
  const wasOffline = !isOnline.value
  isOnline.value = true
  if (wasOffline) {
    reconnected.value = true
    if (reconnectTimer !== undefined) clearTimeout(reconnectTimer)
    reconnectTimer = setTimeout(() => {
      reconnected.value = false
      reconnectTimer = undefined
    }, 3_500)
  }
}

function onGlobalKeydown(event: KeyboardEvent) {
  if (event.isComposing) return
  if (
    !event.altKey &&
    !event.shiftKey &&
    (event.metaKey || event.ctrlKey) &&
    event.key.toLowerCase() === 'k'
  ) {
    const target = event.target as HTMLElement | null
    if (
      target?.isContentEditable ||
      target?.tagName === 'TEXTAREA' ||
      props.mobileOpen ||
      shortcutsOpen.value ||
      (!paletteOpen.value && hasOpenOverlay())
    ) {
      return
    }
    clearChord()
    event.preventDefault()
    paletteOpen.value = !paletteOpen.value
    return
  }
  if (
    !event.altKey &&
    !event.shiftKey &&
    (event.metaKey || event.ctrlKey) &&
    event.key.toLowerCase() === 'b'
  ) {
    if (
      isEditableTarget(event.target) ||
      paletteOpen.value ||
      shortcutsOpen.value ||
      props.mobileOpen ||
      hasOpenOverlay()
    ) {
      return
    }
    clearChord()
    event.preventDefault()
    toggleSidebar()
    return
  }
  if (event.key === 'Escape') {
    clearChord()
    return
  }
  if (
    event.key === '[' &&
    !isEditableTarget(event.target) &&
    !event.metaKey &&
    (!event.ctrlKey || event.altKey)
  ) {
    if (paletteOpen.value || shortcutsOpen.value || props.mobileOpen || hasOpenOverlay()) {
      return
    }
    clearChord()
    event.preventDefault()
    toggleSidebar()
    return
  }
  if (isEditableTarget(event.target) || event.ctrlKey || event.metaKey || event.altKey) {
    clearChord()
    return
  }
  if (event.key === '?') {
    if (!shortcutsOpen.value && (paletteOpen.value || props.mobileOpen || hasOpenOverlay())) {
      return
    }
    clearChord()
    event.preventDefault()
    toggleShortcuts()
    return
  }
  if (event.shiftKey || paletteOpen.value || shortcutsOpen.value || props.mobileOpen || hasOpenOverlay()) {
    clearChord()
    return
  }
  const key = event.key.toLowerCase()
  if (awaitingGo) {
    const destination = chordTargets.value[key]
    clearChord()
    if (destination) {
      event.preventDefault()
      navigate(destination)
    }
    return
  }
  if (key === 'g' && Object.keys(chordTargets.value).length > 0) {
    awaitingGo = true
    chordTimer = setTimeout(clearChord, 800)
  }
}

let desktop: MediaQueryList | undefined

// The drawer trigger lives outside DialogRoot. Restore keyboard focus on
// dismissal and move to the content when a mobile link was followed.
watch(
  () => props.mobileOpen,
  async (open) => {
    if (open) {
      followedLink = false
      return
    }
    await nextTick()
    if (followedLink || desktop?.matches) main.value?.focus({ preventScroll: true })
    else document.getElementById('mobile-navigation-trigger')?.focus({ preventScroll: true })
  },
)

function closeMobileOnDesktop() {
  if (desktop?.matches && props.mobileOpen) emit('update:mobileOpen', false)
}
onMounted(() => {
  isOnline.value = typeof navigator === 'undefined' ? true : navigator.onLine
  desktop = window.matchMedia('(min-width: 64rem)')
  closeMobileOnDesktop()
  syncHeaderHeight()
  if (typeof ResizeObserver !== 'undefined' && headerEl.value) {
    headerObserver = new ResizeObserver(syncHeaderHeight)
    headerObserver.observe(headerEl.value)
  }
  desktop.addEventListener('change', closeMobileOnDesktop)
  window.addEventListener('resize', syncHeaderHeight)
  window.addEventListener('keydown', onGlobalKeydown)
  window.addEventListener('blur', clearChord)
  window.addEventListener('online', handleOnline)
  window.addEventListener('offline', handleOffline)
})
onBeforeUnmount(() => {
  clearChord()
  headerObserver?.disconnect()
  headerObserver = undefined
  if (reconnectTimer !== undefined) clearTimeout(reconnectTimer)
  window.removeEventListener('resize', syncHeaderHeight)
  window.removeEventListener('keydown', onGlobalKeydown)
  window.removeEventListener('blur', clearChord)
  window.removeEventListener('online', handleOnline)
  window.removeEventListener('offline', handleOffline)
})
onUnmounted(() => desktop?.removeEventListener('change', closeMobileOnDesktop))
</script>

<template>
  <div ref="shellRoot" class="flex min-h-dvh overflow-x-clip bg-canvas text-default">
    <UButton
      href="#main-content"
      color="primary"
      variant="solid"
      class="portal-shell-chrome fixed start-3 top-3 z-50 -translate-y-24 focus-visible:translate-y-0"
      @click.prevent="main?.focus({ preventScroll: true })"
    >
      {{ pickText(locale, 'Zum Inhalt springen', 'Skip to content') }}
    </UButton>
    <aside
      id="desktop-navigation"
      :aria-label="pickText(locale, 'Seitenleiste', 'Sidebar')"
      :class="
        cn(
          'portal-shell-chrome dark sidebar-surface sticky top-0 hidden h-dvh shrink-0 flex-col overflow-hidden border-r border-hairline/60 text-default lg:flex',
          collapsed ? 'w-20' : 'w-66',
        )
      "
    >
      <div
        :class="
          cn(
            'flex min-h-18 shrink-0 items-center gap-3 px-4 pt-2',
            collapsed && 'flex-col justify-center gap-2 px-0 py-3',
          )
        "
      >
        <slot name="logo">
          <span
            class="grid size-10 shrink-0 place-items-center rounded-xl bg-white p-1 shadow-sm ring-1 ring-white/20"
          >
            <img :src="brandLogo" class="size-full object-contain" alt="" />
          </span>
        </slot>
        <span
          :class="
            collapsed
              ? 'sr-only'
              : 'min-w-0 flex-1 truncate font-display text-xl font-semibold tracking-tight'
          "
          >{{ brand }}</span
        >
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          :icon="collapsed ? 'i-lucide-panel-left-open' : 'i-lucide-panel-left-close'"
          :ui="{ leadingIcon: 'size-5' }"
          class="size-11 shrink-0 rounded-xl text-muted"
          :title="
            collapsed
              ? pickText(locale, 'Navigation ausklappen ([ / Strg+B)', 'Expand navigation ([ / Ctrl+B)')
              : pickText(locale, 'Navigation einklappen ([ / Strg+B)', 'Collapse navigation ([ / Ctrl+B)')
          "
          aria-controls="desktop-navigation"
          :aria-expanded="!collapsed"
          aria-keyshortcuts="[ Control+B Meta+B"
          :aria-label="
            collapsed
              ? pickText(locale, 'Navigation ausklappen', 'Expand navigation')
              : pickText(locale, 'Navigation einklappen', 'Collapse navigation')
          "
          @click="toggleSidebar"
        />
      </div>
      <ShellNavigation v-bind="navigation" :collapsed="collapsed" rail @follow="onFollow($event)" />
    </aside>

    <USlideover
      :open="mobileOpen"
      :title="brand"
      :description="pickText(locale, 'Hauptnavigation', 'Main navigation')"
      side="left"
      :ui="{
        content:
          'w-[min(21rem,93%)] max-w-[21rem] rounded-r-3xl border-r pt-[max(1.25rem,env(safe-area-inset-top))] pb-[env(safe-area-inset-bottom)]',
        header: 'surface-hero tone-blue border-b border-hairline px-5 pb-4',
        body: 'p-5',
      }"
      @update:open="emit('update:mobileOpen', $event)"
    >
      <template #title>
        <span class="flex items-center gap-2 font-display text-lg font-semibold tracking-tight wrap-anywhere">
          <slot name="logo">
            <img :src="brandLogo" class="size-7 shrink-0 object-contain" alt="" />
          </slot>
          <span>{{ brand }}</span>
        </span>
      </template>
      <template #body>
        <div class="mb-4">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            icon="i-lucide-search"
            class="w-full justify-start gap-2.5 rounded-full text-muted hover:text-default"
            :aria-label="pickText(locale, 'Schnellsuche öffnen', 'Open quick search')"
            @click="openPaletteFromDrawer"
          >
            <span class="truncate">{{ pickText(locale, 'Schnellsuche', 'Quick search') }}</span>
          </UButton>
        </div>
        <ShellNavigation v-bind="navigation" @follow="onFollow($event)" @sign-out="emit('signOut')" />
      </template>
    </USlideover>

    <div class="min-w-0 flex-1">
      <header
        ref="headerEl"
        class="portal-shell-chrome sticky top-0 z-30 border-b border-hairline bg-surface px-3 pt-[env(safe-area-inset-top)] shadow-2xs sm:px-5 lg:px-6"
      >
        <div class="flex min-h-16 flex-wrap items-center gap-1.5 py-2 sm:flex-nowrap sm:gap-3">
          <UButton
            :to="homeTo"
            color="neutral"
            variant="outline"
            size="sm"
            square
            icon="i-lucide-house"
            :ui="{ leadingIcon: 'size-5' }"
            class="size-11 shrink-0 rounded-xl bg-transparent text-default"
            :aria-label="pickText(locale, 'Startseite', 'Home')"
            :title="pickText(locale, 'Startseite', 'Home')"
          />
          <div class="min-w-0 flex-1">
            <RouterLink
              v-if="parentLink"
              :to="parentLink.to"
              class="inline-flex max-w-full items-center gap-0.5 text-xs font-medium text-muted transition-colors hover:text-default focus-visible:outline-none focus-visible:underline"
            >
              <UIcon name="i-lucide-chevron-left" class="size-3.5 shrink-0" aria-hidden="true" />
              <span class="truncate">{{ parentLink.label }}</span>
            </RouterLink>
            <h1
              class="truncate font-display text-base font-semibold tracking-tight sm:text-lg"
              :title="title"
            >
              {{ title }}
            </h1>
          </div>
          <HeaderSearch
            v-if="search"
            compact-mobile
            show-palette
            class="shrink-0 sm:w-52 md:w-60 lg:w-72 xl:w-96"
            :placeholder="pickText(locale, 'Im Portal suchen', 'Search portal')"
            :label="pickText(locale, 'Im Portal suchen', 'Search portal')"
            :link-label="pickText(locale, 'Portal durchsuchen', 'Search portal')"
            :clear-label="pickText(locale, 'Suche leeren', 'Clear search')"
            :palette-label="pickText(locale, 'Schnellsuche öffnen', 'Open quick search')"
            :palette-title="pickText(locale, 'Schnellsuche (Strg+K / ⌘K)', 'Quick search (Ctrl+K / ⌘K)')"
            @submit="emit('search', $event)"
            @open-palette="paletteOpen = true"
          />
          <UButton
            v-else
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-search"
            class="hidden h-10 min-h-10 shrink-0 gap-2 rounded-full text-muted hover:text-default sm:inline-flex"
            :aria-label="pickText(locale, 'Schnellsuche öffnen', 'Open quick search')"
            aria-keyshortcuts="Control+K Meta+K"
            :title="pickText(locale, 'Schnellsuche (Strg+K / ⌘K)', 'Quick search (Ctrl+K / ⌘K)')"
            @click="paletteOpen = true"
          >
            <span>{{ pickText(locale, 'Schnellsuche', 'Quick search') }}</span>
            <kbd
              class="hidden rounded border border-hairline bg-surface-muted px-1.5 py-0.5 font-sans text-[0.65rem] font-medium text-muted md:inline"
            >
              ⌘K
            </kbd>
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            icon="i-lucide-keyboard"
            class="hidden size-9 min-h-9 shrink-0 rounded-full text-muted hover:text-default lg:inline-flex"
            :aria-label="pickText(locale, 'Tastaturkürzel anzeigen', 'Show keyboard shortcuts')"
            aria-keyshortcuts="?"
            :title="pickText(locale, 'Tastaturkürzel (?)', 'Keyboard shortcuts (?)')"
            @click="toggleShortcuts"
          />
          <div
            v-if="$slots.actions"
            class="order-last flex w-full flex-wrap items-center gap-2 sm:order-none sm:w-auto sm:flex-nowrap"
          >
            <slot name="actions" />
          </div>
          <div v-if="$slots.user" class="flex shrink-0 items-center gap-1.5 sm:gap-2">
            <slot name="user" />
          </div>
          <UButton
            id="mobile-navigation-trigger"
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            icon="i-lucide-menu"
            :ui="{ leadingIcon: 'size-6' }"
            class="size-11 shrink-0 rounded-xl text-default lg:hidden"
            :aria-label="pickText(locale, 'Navigation öffnen', 'Open navigation')"
            aria-haspopup="dialog"
            :aria-expanded="mobileOpen"
            @click="emit('update:mobileOpen', true)"
          />
        </div>
      </header>

      <Transition name="portal-banner">
        <div
          v-if="!isOnline || reconnected || authNotice"
          class="portal-shell-chrome sticky top-[var(--shell-header-h,4rem)] z-20 space-y-2 border-b border-hairline bg-canvas px-3 py-2 sm:px-5 lg:px-6"
        >
          <Transition name="portal-banner" mode="out-in">
            <div
              v-if="!isOnline"
              key="offline"
              role="status"
              class="flex items-center gap-2 rounded-xl border border-warning/40 bg-warning/10 px-3 py-2 text-xs font-medium text-default"
            >
              <UIcon name="i-lucide-wifi-off" class="size-4 shrink-0 text-warning" aria-hidden="true" />
              <span>{{
                pickText(
                  locale,
                  'Keine Internetverbindung – gespeicherte Inhalte bleiben sichtbar.',
                  'No internet connection – cached content remains visible.',
                )
              }}</span>
            </div>
            <div
              v-else-if="reconnected"
              key="reconnected"
              role="status"
              class="flex items-center gap-2 rounded-xl border border-success/40 bg-success/10 px-3 py-2 text-xs font-medium text-default"
            >
              <UIcon name="i-lucide-wifi" class="size-4 shrink-0 text-success" aria-hidden="true" />
              <span>{{ pickText(locale, 'Verbindung wiederhergestellt.', 'Connection restored.') }}</span>
            </div>
          </Transition>
          <Transition name="portal-banner">
            <UAlert
              v-if="authNotice"
              key="auth-notice"
              color="warning"
              variant="soft"
              role="status"
              :description="authNotice"
              class="py-2 text-xs"
            />
          </Transition>
        </div>
      </Transition>

      <div
        class="mx-auto flex w-full max-w-[100rem] items-start gap-6 p-4 pb-0 sm:p-6 sm:pb-0 lg:p-8 lg:pb-0"
      >
        <main
          ref="main"
          id="main-content"
          tabindex="-1"
          class="min-w-0 flex-1 scroll-mt-[calc(var(--shell-header-h,4rem)+1rem)] pb-[calc(5rem+env(safe-area-inset-bottom))] focus:outline-none lg:pb-8 [&_:focus-visible]:scroll-mt-[calc(var(--shell-header-h,4rem)+1rem)]"
        >
          <slot />
        </main>
        <slot name="inspector" />
      </div>
    </div>

    <nav
      v-if="mobileBottomItems.length"
      :aria-label="pickText(locale, 'Schnellnavigation', 'Quick navigation')"
      class="portal-shell-chrome fixed inset-x-0 bottom-0 z-30 border-t border-hairline bg-surface px-1 pb-[env(safe-area-inset-bottom)] lg:hidden"
    >
      <ul class="grid auto-cols-fr grid-flow-col">
        <li v-for="item in mobileBottomItems" :key="item.to" class="min-w-0">
          <RouterLink
            :to="item.to"
            :aria-current="item.active ? 'page' : undefined"
            :class="
              cn(
                'flex min-h-14 min-w-0 flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1.5 text-[0.6875rem] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                item.active ? 'text-primary' : 'text-muted hover:text-default',
              )
            "
            @click="onFollow(item.to)"
          >
            <UIcon :name="item.icon ?? 'i-lucide-circle'" class="size-5 shrink-0" aria-hidden="true" />
            <span class="max-w-full truncate">{{ item.shortLabel }}</span>
          </RouterLink>
        </li>
      </ul>
    </nav>

    <CommandPalette
      v-if="paletteLoaded || paletteOpen"
      v-model:open="paletteOpen"
      :groups="groups"
      :hub-routes="hubRoutes"
      :recent-routes="recentRoutes"
      :home-to="homeTo"
      :search-enabled="search"
      :theme="theme"
      :locale="locale"
      :collapsed="collapsed"
      :search-live="searchLive"
      @follow="onFollow"
      @search="emit('search', $event)"
      @update:theme="emit('update:theme', $event)"
      @update:locale="emit('update:locale', $event)"
      @toggle-sidebar="toggleSidebar"
      @show-shortcuts="openShortcutsFromPalette"
    />
    <ShortcutsDialog
      v-if="shortcutsLoaded"
      v-model:open="shortcutsOpen"
      :chord-targets="chordTargets"
      :locale="locale"
    />
  </div>
</template>
