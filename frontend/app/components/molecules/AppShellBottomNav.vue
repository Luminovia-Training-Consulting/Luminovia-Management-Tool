<script setup lang="ts">
import { RouterLink } from 'vue-router'
import type { MobileBottomItem } from '~/composables/shell/useAppShell'
import { pickText, type AppLocale } from '~/lib/i18n'
import { cn } from '~/lib/utils'

defineProps<{
  items: readonly MobileBottomItem[]
  locale: AppLocale
}>()

const emit = defineEmits<{
  follow: [to: string]
}>()
</script>

<template>
  <nav
    v-if="items.length"
    :aria-label="pickText(locale, 'Schnellnavigation', 'Quick navigation')"
    class="portal-shell-chrome fixed inset-x-0 bottom-0 z-30 border-t border-hairline bg-surface px-1 pb-[env(safe-area-inset-bottom)] lg:hidden"
  >
    <ul class="grid auto-cols-fr grid-flow-col">
      <li v-for="item in items" :key="item.to" class="min-w-0">
        <RouterLink
          :to="item.to"
          :aria-current="item.active ? 'page' : undefined"
          :class="
            cn(
              'flex min-h-14 min-w-0 flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1.5 text-[0.6875rem] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
              item.active ? 'text-primary' : 'text-muted hover:text-default',
            )
          "
          @click="emit('follow', item.to)"
        >
          <UIcon :name="item.icon ?? 'i-lucide-circle'" class="size-5 shrink-0" aria-hidden="true" />
          <span class="max-w-full truncate">{{ item.shortLabel }}</span>
        </RouterLink>
      </li>
    </ul>
  </nav>
</template>
