<script setup lang="ts">
import { House, Keyboard, Menu, PanelLeftClose, PanelLeftOpen, Search } from 'lucide-vue-next'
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
import type { NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
import HeaderSearch from '~/components/molecules/HeaderSearch.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import Button from '~/components/ui/Button.vue'
import { cn } from '~/lib/utils'

const CommandPalette = defineAsyncComponent(() => import('~/components/molecules/CommandPalette.vue'))
const ShortcutsDialog = defineAsyncComponent(() => import('~/components/organisms/ShortcutsDialog.vue'))

type Theme = 'light' | 'dark' | 'system'
const props = withDefaults(
  defineProps<{
    groups: readonly NavigationGroupData[]
    title: string
    subtitle?: string
    build: string | number
    brand?: string
    /** Logo shown next to the brand name; defaults to the static Luminovia mark. */
    brandLogo?: string
    collapsed?: boolean
    mobileOpen?: boolean
    theme?: Theme
    /** Target of the header home button. */
    homeTo?: string
    /** Show the global "Im Portal suchen" bar (desktop inline, mobile below the toolbar). */
    search?: boolean
    /** Show an Abmelden action in the navigation footer (especially mobile drawer). */
    showSignOut?: boolean
    signingOut?: boolean
  }>(),
  {
    brand: 'Luminovia',
    brandLogo: '/brand/luminovia-logo-mark-160.webp',
    collapsed: false,
    mobileOpen: false,
    theme: 'system',
    homeTo: '/',
    search: false,
    showSignOut: false,
    signingOut: false,
  },
)
const emit = defineEmits<{
  'update:collapsed': [value: boolean]
  'update:mobileOpen': [value: boolean]
  'update:theme': [value: Theme]
  navigate: [to: string]
  search: [term: string]
  signOut: []
}>()

const main = ref<HTMLElement>()
const paletteOpen = ref(false)
const paletteLoaded = ref(false)
const shortcutsOpen = ref(false)
const shortcutsLoaded = ref(false)
watch(
  paletteOpen,
  (open) => {
    if (open) paletteLoaded.value = true
  },
  { flush: 'sync' },
)
const navigation = computed(() => ({
  groups: props.groups,
  build: props.build,
  theme: props.theme,
  showSignOut: props.showSignOut,
  signingOut: props.signingOut,
}))
const chordTargets = computed<Record<string, string>>(() => {
  const allowed = new Set(props.groups.flatMap((group) => group.items.map((item) => item.to)))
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

function isEditableTarget(target: EventTarget | null): boolean {
  const element = target instanceof HTMLElement ? target : null
  if (!element) return false
  if (element.isContentEditable) return true
  return element.tagName === 'INPUT' || element.tagName === 'TEXTAREA' || element.tagName === 'SELECT'
}

function navigate(to: string) {
  clearChord()
  followedLink = !!props.mobileOpen
  if (props.mobileOpen) emit('update:mobileOpen', false)
  emit('navigate', to)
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
    if (target?.isContentEditable || target?.tagName === 'TEXTAREA') return
    clearChord()
    event.preventDefault()
    paletteOpen.value = !paletteOpen.value
    return
  }
  if (event.key === 'Escape') {
    clearChord()
    return
  }
  if (isEditableTarget(event.target) || event.ctrlKey || event.metaKey || event.altKey) {
    clearChord()
    return
  }
  if (event.key === '?') {
    if (
      !shortcutsOpen.value &&
      (paletteOpen.value || props.mobileOpen || document.querySelector('[role="dialog"]'))
    ) {
      return
    }
    clearChord()
    event.preventDefault()
    toggleShortcuts()
    return
  }
  if (
    event.shiftKey ||
    paletteOpen.value ||
    shortcutsOpen.value ||
    props.mobileOpen ||
    document.querySelector('[role="dialog"]')
  ) {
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
  desktop = window.matchMedia('(min-width: 64rem)')
  closeMobileOnDesktop()
  desktop.addEventListener('change', closeMobileOnDesktop)
  window.addEventListener('keydown', onGlobalKeydown)
  window.addEventListener('blur', clearChord)
})
onBeforeUnmount(() => {
  clearChord()
  window.removeEventListener('keydown', onGlobalKeydown)
  window.removeEventListener('blur', clearChord)
})
onUnmounted(() => desktop?.removeEventListener('change', closeMobileOnDesktop))
</script>

<template>
  <div class="flex min-h-dvh bg-canvas text-foreground">
    <Button as-child class="fixed start-3 top-3 z-50 -translate-y-24 focus-visible:translate-y-0">
      <a href="#main-content" @click.prevent="main?.focus()">Zum Inhalt springen</a>
    </Button>
    <aside
      id="desktop-navigation"
      :class="
        cn(
          'dark sidebar-surface sticky top-0 hidden h-dvh shrink-0 flex-col overflow-hidden border-r border-hairline/60 text-foreground motion-safe:transition-[width] duration-200 lg:flex',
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
        <Button
          type="button"
          variant="ghost"
          size="icon"
          class="shrink-0 rounded-xl text-muted-foreground"
          :title="collapsed ? 'Navigation ausklappen' : 'Navigation einklappen'"
          aria-controls="desktop-navigation"
          :aria-expanded="!collapsed"
          :aria-label="collapsed ? 'Navigation ausklappen' : 'Navigation einklappen'"
          @click="emit('update:collapsed', !collapsed)"
        >
          <component :is="collapsed ? PanelLeftOpen : PanelLeftClose" class="size-5" aria-hidden="true" />
        </Button>
      </div>
      <ShellNavigation
        v-bind="navigation"
        :collapsed="collapsed"
        rail
        @navigate="navigate"
        @update:theme="emit('update:theme', $event)"
      />
    </aside>

    <PanelDrawer
      :open="mobileOpen"
      :title="brand"
      description="Hauptnavigation"
      side="left"
      @update:open="emit('update:mobileOpen', $event)"
    >
      <template #icon>
        <slot name="logo">
          <img :src="brandLogo" class="size-7 shrink-0 object-contain" alt="" />
        </slot>
      </template>
      <ShellNavigation
        v-bind="navigation"
        @navigate="navigate"
        @update:theme="emit('update:theme', $event)"
        @sign-out="emit('signOut')"
      />
    </PanelDrawer>

    <div class="min-w-0 flex-1">
      <header
        class="sticky top-0 z-30 border-b border-hairline bg-surface/90 px-3 pt-[env(safe-area-inset-top)] shadow-2xs backdrop-blur-md sm:px-5 lg:px-6"
      >
        <div class="flex min-h-16 flex-wrap items-center gap-2 py-2 sm:gap-3">
          <Button
            as-child
            variant="outline"
            size="icon"
            class="shrink-0 rounded-xl bg-transparent text-foreground [&_svg]:size-5"
          >
            <RouterLink :to="homeTo" aria-label="Startseite" title="Startseite">
              <House aria-hidden="true" />
            </RouterLink>
          </Button>
          <div class="min-w-0 flex-1 lg:max-w-xs lg:flex-none xl:max-w-sm">
            <h1
              class="truncate font-display text-base font-semibold tracking-tight sm:text-lg"
              :title="title"
            >
              {{ title }}
            </h1>
            <p v-if="subtitle" class="mt-0.5 truncate text-sm text-muted-foreground max-lg:sr-only">
              {{ subtitle }}
            </p>
          </div>
          <HeaderSearch
            v-if="search"
            class="mx-auto hidden w-full max-w-xl flex-1 lg:flex"
            @submit="emit('search', $event)"
          />
          <div v-else class="hidden flex-1 lg:block" />
          <Button
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            class="shrink-0 gap-2 text-muted-foreground hover:text-foreground max-sm:size-9 max-sm:px-0"
            aria-label="Schnellsuche öffnen"
            aria-keyshortcuts="Control+K Meta+K"
            title="Schnellsuche (Strg+K / ⌘K)"
            @click="paletteOpen = true"
          >
            <Search class="size-4" aria-hidden="true" />
            <span class="hidden sm:inline">Schnellsuche</span>
            <kbd
              class="hidden rounded border border-hairline bg-surface-muted px-1.5 py-0.5 font-sans text-[0.65rem] font-medium text-muted-foreground md:inline"
            >
              ⌘K
            </kbd>
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            shape="pill"
            class="hidden shrink-0 text-muted-foreground hover:text-foreground sm:inline-flex"
            aria-label="Tastaturkürzel anzeigen"
            aria-keyshortcuts="?"
            title="Tastaturkürzel (?)"
            @click="toggleShortcuts"
          >
            <Keyboard class="size-4" aria-hidden="true" />
          </Button>
          <div
            v-if="$slots.actions"
            class="order-last flex w-full flex-wrap items-center gap-2 sm:order-none sm:w-auto"
          >
            <slot name="actions" />
          </div>
          <div v-if="$slots.user" class="flex shrink-0 items-center gap-1.5 sm:gap-2">
            <slot name="user" />
          </div>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            class="shrink-0 rounded-xl text-foreground lg:hidden"
            id="mobile-navigation-trigger"
            aria-label="Navigation öffnen"
            aria-haspopup="dialog"
            :aria-expanded="mobileOpen"
            @click="emit('update:mobileOpen', true)"
          >
            <Menu class="size-6" aria-hidden="true" />
          </Button>
        </div>
        <HeaderSearch v-if="search" class="mb-3 lg:hidden" @submit="emit('search', $event)" />
      </header>
      <div class="mx-auto flex w-full max-w-[100rem] items-start gap-6 p-4 sm:p-6 lg:p-8">
        <main
          ref="main"
          id="main-content"
          tabindex="-1"
          class="min-w-0 flex-1 scroll-mt-20 focus:outline-none [&_:focus-visible]:scroll-mt-20"
        >
          <slot />
        </main>
        <slot name="inspector" />
      </div>
    </div>
    <CommandPalette
      v-if="paletteLoaded || paletteOpen"
      v-model:open="paletteOpen"
      :groups="groups"
      :home-to="homeTo"
      :search-enabled="search"
      @navigate="navigate"
      @search="emit('search', $event)"
    />
    <ShortcutsDialog v-if="shortcutsLoaded" v-model:open="shortcutsOpen" />
  </div>
</template>
