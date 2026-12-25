<script setup lang="ts">
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'
import PortalToggleGroup from '~/components/atoms/PortalToggleGroup.vue'
import ThemePicker from '~/components/atoms/ThemePicker.vue'
import { shellMessages, type AppLocale } from '~/lib/i18n'

type Theme = 'light' | 'dark' | 'system'

const props = withDefaults(
  defineProps<{
    avatarUrl?: string | null
    displayName?: string
    email?: string
    roleLabel?: string
    theme: Theme
    portal: boolean
    canViewFiles?: boolean
    canViewContracts?: boolean
    busy?: boolean
    locale?: AppLocale
  }>(),
  {
    avatarUrl: null,
    displayName: '',
    email: '',
    roleLabel: '',
    canViewFiles: false,
    canViewContracts: false,
    locale: 'de',
  },
)

const emit = defineEmits<{
  'update:theme': [value: Theme]
  'update:locale': [value: AppLocale]
  signOut: []
}>()

const localeChoices = [
  { value: 'de', label: 'DE' },
  { value: 'en', label: 'EN' },
] as const

const labels = computed(() => shellMessages[props.locale])
const open = ref(false)
const linkClass =
  'flex min-h-11 w-full items-center gap-2.5 rounded-xl px-3 py-2 text-sm font-medium text-foreground transition-colors hover:bg-surface-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none lg:min-h-10'

const cleanName = computed(() => props.displayName.trim())
const cleanEmail = computed(() => props.email.trim())
const hasIdentity = computed(() => Boolean(cleanName.value || cleanEmail.value || props.roleLabel))
const primaryIdentity = computed(() => cleanName.value || cleanEmail.value || labels.value.accountNav)
const secondaryEmail = computed(() => (cleanName.value && cleanEmail.value ? cleanEmail.value : ''))
const initials = computed(() => {
  const source = cleanName.value || cleanEmail.value.split('@', 1)[0] || ''
  const parts = source
    .split(/[\s._+-]+/)
    .map((part) => part.trim())
    .filter(Boolean)
  if (!parts.length) return ''
  if (parts.length >= 2) {
    const first = Array.from(parts[0]!)[0] ?? ''
    const last = Array.from(parts[parts.length - 1]!)[0] ?? ''
    return (first + last).toUpperCase()
  }
  return Array.from(parts[0]!).slice(0, 2).join('').toUpperCase()
})

function selectLocale(value: unknown) {
  if (value === 'de' || value === 'en') emit('update:locale', value)
}

function close() {
  open.value = false
}
function handleSignOut() {
  open.value = false
  emit('signOut')
}
</script>

<template>
  <UPopover
    v-model:open="open"
    :content="{ align: 'end', sideOffset: 6 }"
    :ui="{ content: 'w-80 max-w-[calc(100vw-2rem)] rounded-2xl p-3' }"
  >
    <UButton
      color="neutral"
      variant="ghost"
      size="sm"
      square
      class="size-11 shrink-0 rounded-full p-0 hover:ring-2 hover:ring-primary/40"
      :aria-label="labels.accountAndSettings"
      :title="labels.accountAndSettings"
    >
      <UAvatar
        :src="avatarUrl || undefined"
        :alt="primaryIdentity"
        class="size-10 border-2 border-primary/30 bg-primary/10 text-primary"
      >
        <span
          v-if="initials"
          class="flex size-full items-center justify-center rounded-full bg-primary/12 text-xs font-semibold tracking-wide text-primary"
        >
          {{ initials }}
        </span>
        <UIcon v-else name="i-lucide-user-round" class="size-5 text-primary" aria-hidden="true" />
      </UAvatar>
    </UButton>
    <template #content>
      <div class="grid gap-1">
        <div v-if="hasIdentity" class="flex items-center gap-3 rounded-xl bg-surface-muted/60 p-2.5">
          <UAvatar
            :src="avatarUrl || undefined"
            :alt="primaryIdentity"
            class="size-11 shrink-0 border border-hairline bg-primary/10"
          >
            <span
              v-if="initials"
              class="flex size-full items-center justify-center rounded-full bg-primary/12 text-sm font-semibold tracking-wide text-primary"
            >
              {{ initials }}
            </span>
            <UIcon v-else name="i-lucide-user-round" class="size-5 text-primary" aria-hidden="true" />
          </UAvatar>
          <div class="min-w-0 flex-1 space-y-0.5">
            <p class="truncate font-display text-sm font-semibold text-foreground">{{ primaryIdentity }}</p>
            <p v-if="secondaryEmail" class="truncate text-xs text-muted">{{ secondaryEmail }}</p>
            <UBadge
              v-if="roleLabel"
              color="neutral"
              variant="subtle"
              class="tone-blue mt-1 bg-tone/15 px-2 py-0.5 text-[0.6875rem] text-tone ring-1 ring-inset ring-tone/30"
            >
              {{ roleLabel }}
            </UBadge>
          </div>
        </div>
        <USeparator v-if="hasIdentity" class="my-2" />
        <nav :aria-label="labels.accountNav" class="grid gap-0.5">
          <template v-if="portal">
            <RouterLink
              to="/profile"
              :class="linkClass"
              active-class="bg-primary/10 text-primary"
              @click="close"
            >
              <UIcon name="i-lucide-user-round" class="size-4 text-calendar" aria-hidden="true" />
              {{ labels.myProfile }}
            </RouterLink>
            <RouterLink
              v-if="canViewFiles"
              to="/files"
              :class="linkClass"
              active-class="bg-primary/10 text-primary"
              @click="close"
            >
              <UIcon name="i-lucide-folder-open" class="size-4 text-calendar-pink" aria-hidden="true" />
              {{ labels.myFiles }}
            </RouterLink>
            <RouterLink
              v-if="canViewContracts"
              to="/profile/contracts"
              :class="linkClass"
              active-class="bg-primary/10 text-primary"
              @click="close"
            >
              <UIcon name="i-lucide-file-signature" class="size-4 text-calendar-mint" aria-hidden="true" />
              {{ labels.myContracts }}
            </RouterLink>
            <RouterLink
              to="/settings"
              :class="linkClass"
              active-class="bg-primary/10 text-primary"
              @click="close"
            >
              <UIcon
                name="i-lucide-sliders-horizontal"
                class="size-4 text-calendar-lilac"
                aria-hidden="true"
              />
              {{ labels.settings }}
            </RouterLink>
          </template>
          <RouterLink
            v-else
            to="/settings"
            :class="linkClass"
            active-class="bg-primary/10 text-primary"
            @click="close"
          >
            <UIcon name="i-lucide-sliders-horizontal" class="size-4 text-calendar-lilac" aria-hidden="true" />
            {{ labels.settings }}
          </RouterLink>
        </nav>
        <USeparator class="my-2" />
        <div class="grid gap-2 px-1">
          <p class="px-2 text-xs font-semibold tracking-[0.12em] text-muted uppercase">
            {{ labels.themeLabel }}
          </p>
          <ThemePicker
            :model-value="theme"
            :locale="locale"
            @update:model-value="emit('update:theme', $event)"
          />
          <div class="flex items-center justify-between gap-2 px-1 pt-1">
            <p class="px-1 text-xs font-semibold tracking-[0.12em] text-muted uppercase">
              {{ labels.languageLabel }}
            </p>
            <PortalToggleGroup
              type="single"
              :model-value="locale"
              :items="localeChoices"
              :label="labels.languageLabel"
              class="shrink-0"
              item-class="min-h-11 min-w-11 px-2 lg:min-h-8 lg:min-w-10"
              @update:model-value="selectLocale"
            />
          </div>
        </div>
        <USeparator class="my-2" />
        <UButton
          color="error"
          variant="ghost"
          icon="i-lucide-log-out"
          class="min-h-11 w-full justify-start gap-2.5 rounded-xl px-3 lg:min-h-10"
          :disabled="busy"
          @click="handleSignOut"
        >
          {{ labels.signOut }}
        </UButton>
      </div>
    </template>
  </UPopover>
</template>
