<script setup lang="ts">
import { pickText, type AppLocale } from '~/lib/i18n'

defineProps<{
  isOnline: boolean
  reconnected: boolean
  authNotice: string
  locale: AppLocale
}>()
</script>

<template>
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
</template>
