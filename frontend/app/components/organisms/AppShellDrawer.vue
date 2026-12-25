<script setup lang="ts">
import type { NavigationGroupData, NavigationItem } from '~/components/molecules/NavigationGroup.vue'
import ShellNavigation from '~/components/organisms/ShellNavigation.vue'
import { pickText, type AppLocale } from '~/lib/i18n'

defineProps<{
  open: boolean
  groups: readonly NavigationGroupData[]
  footerItems: readonly NavigationItem[]
  build: string | number
  locale: AppLocale
  showSignOut: boolean
  signingOut: boolean
  brand: string
  brandLogo: string
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  openPalette: []
  follow: [to: string | undefined]
  signOut: []
}>()
</script>

<template>
  <USlideover
    :open="open"
    :title="brand"
    :description="pickText(locale, 'Hauptnavigation', 'Main navigation')"
    side="left"
    :ui="{
      content:
        'w-[min(21rem,93%)] max-w-[21rem] rounded-r-3xl border-r pt-[max(1.25rem,env(safe-area-inset-top))] pb-[env(safe-area-inset-bottom)]',
      header: 'surface-hero tone-blue border-b border-hairline px-5 pb-4',
      body: 'p-5',
    }"
    @update:open="emit('update:open', $event)"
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
          @click="emit('openPalette')"
        >
          <span class="truncate">{{ pickText(locale, 'Schnellsuche', 'Quick search') }}</span>
        </UButton>
      </div>
      <ShellNavigation
        :groups="groups"
        :footer-items="footerItems"
        :build="build"
        :locale="locale"
        :show-sign-out="showSignOut"
        :signing-out="signingOut"
        @follow="emit('follow', $event)"
        @sign-out="emit('signOut')"
      />
    </template>
  </USlideover>
</template>
