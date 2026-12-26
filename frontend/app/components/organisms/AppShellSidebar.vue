<script setup lang="ts">
import type { NavigationGroupData, NavigationItem } from '~/components/molecules/NavigationGroup.vue'
import ShellNavigation from '~/components/organisms/ShellNavigation.vue'
import { pickText, type AppLocale } from '~/lib/i18n'
import { cn } from '~/lib/utils'

defineProps<{
  groups: readonly NavigationGroupData[]
  footerItems: readonly NavigationItem[]
  build: string | number
  locale: AppLocale
  showSignOut: boolean
  signingOut: boolean
  brand: string
  brandLogo: string
  collapsed: boolean
}>()

const emit = defineEmits<{
  toggle: []
  follow: [to: string | undefined]
}>()
</script>

<template>
  <aside
    id="desktop-navigation"
    :aria-label="pickText(locale, 'Seitenleiste', 'Sidebar')"
    :class="
      cn(
        'portal-shell-chrome dark sidebar-surface sticky top-0 hidden h-dvh shrink-0 flex-col overflow-hidden border-r border-hairline/60 text-default lg:flex',
        collapsed ? 'w-20' : 'w-72',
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
          collapsed ? 'sr-only' : 'min-w-0 flex-1 truncate font-display text-xl font-semibold tracking-tight'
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
        @click="emit('toggle')"
      />
    </div>
    <ShellNavigation
      :groups="groups"
      :footer-items="footerItems"
      :build="build"
      :locale="locale"
      :show-sign-out="showSignOut"
      :signing-out="signingOut"
      :collapsed="collapsed"
      rail
      @follow="emit('follow', $event)"
    />
  </aside>
</template>
