<script setup lang="ts">
import { defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import AppShellBottomNav from '~/components/molecules/AppShellBottomNav.vue'
import AppShellStatusBanners from '~/components/molecules/AppShellStatusBanners.vue'
import HeaderSearch from '~/components/molecules/HeaderSearch.vue'
import type { NavigationGroupData, NavigationItem } from '~/components/molecules/NavigationGroup.vue'
import AppShellDrawer from '~/components/organisms/AppShellDrawer.vue'
import AppShellSidebar from '~/components/organisms/AppShellSidebar.vue'
import { useAppShell } from '~/composables/shell/useAppShell'
import { pickText, type AppLocale } from '~/lib/i18n'
import type { HubRouteEntry } from '~/lib/navigation'
import type { SearchItem } from '~/lib/portal-search'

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

onMounted(() => {
  syncHeaderHeight()
  if (typeof ResizeObserver !== 'undefined' && headerEl.value) {
    headerObserver = new ResizeObserver(syncHeaderHeight)
    headerObserver.observe(headerEl.value)
  }
  window.addEventListener('resize', syncHeaderHeight)
})

onBeforeUnmount(() => {
  headerObserver?.disconnect()
  headerObserver = undefined
  window.removeEventListener('resize', syncHeaderHeight)
})

const {
  paletteOpen,
  paletteLoaded,
  shortcutsOpen,
  shortcutsLoaded,
  isOnline,
  reconnected,
  mobileBottomItems,
  chordTargets,
  toggleShortcuts,
  openShortcutsFromPalette,
  openPaletteFromDrawer,
  toggleSidebar,
  onFollow,
} = useAppShell(props, main, {
  setCollapsed: (value) => emit('update:collapsed', value),
  setMobileOpen: (value) => emit('update:mobileOpen', value),
  navigate: (to) => emit('navigate', to),
})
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
    <AppShellSidebar
      :groups="groups"
      :footer-items="footerItems"
      :build="build"
      :locale="locale"
      :show-sign-out="showSignOut"
      :signing-out="signingOut"
      :brand="brand"
      :brand-logo="brandLogo"
      :collapsed="collapsed"
      @toggle="toggleSidebar"
      @follow="onFollow($event)"
    >
      <template v-if="$slots.logo" #logo><slot name="logo" /></template>
    </AppShellSidebar>

    <AppShellDrawer
      :open="mobileOpen"
      :groups="groups"
      :footer-items="footerItems"
      :build="build"
      :locale="locale"
      :show-sign-out="showSignOut"
      :signing-out="signingOut"
      :brand="brand"
      :brand-logo="brandLogo"
      @update:open="emit('update:mobileOpen', $event)"
      @open-palette="openPaletteFromDrawer"
      @follow="onFollow($event)"
      @sign-out="emit('signOut')"
    >
      <template v-if="$slots.logo" #logo><slot name="logo" /></template>
    </AppShellDrawer>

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

      <AppShellStatusBanners
        :is-online="isOnline"
        :reconnected="reconnected"
        :auth-notice="authNotice"
        :locale="locale"
      />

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

    <AppShellBottomNav :items="mobileBottomItems" :locale="locale" @follow="onFollow($event)" />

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
