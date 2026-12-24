<script setup lang="ts">
import { FileSignature, FolderOpen, LogOut, SlidersHorizontal, UserRound } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'
import ThemePicker from '~/components/atoms/ThemePicker.vue'
import Avatar from '~/components/ui/Avatar.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Popover from '~/components/ui/Popover.vue'
import Separator from '~/components/ui/Separator.vue'
import ToggleGroup from '~/components/ui/ToggleGroup.vue'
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
    busy?: boolean
    locale?: AppLocale
  }>(),
  { avatarUrl: null, displayName: '', email: '', roleLabel: '', locale: 'de' },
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
  'flex min-h-10 w-full items-center gap-2.5 rounded-xl px-3 py-2 text-sm font-medium text-foreground transition-colors hover:bg-surface-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none'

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
  <Popover v-model:open="open" align="end" class="w-80 rounded-2xl p-3">
    <template #trigger>
      <Button
        variant="ghost"
        size="icon"
        shape="pill"
        class="size-11 shrink-0 rounded-full p-0 hover:ring-2 hover:ring-primary/40"
        :aria-label="labels.accountAndSettings"
        :title="labels.accountAndSettings"
      >
        <Avatar
          :src="avatarUrl || undefined"
          :alt="primaryIdentity"
          size="default"
          class="size-10 border-2 border-primary/30 bg-primary/10 text-primary"
        >
          <span
            v-if="initials"
            class="flex size-full items-center justify-center bg-primary/12 text-xs font-semibold tracking-wide text-primary"
          >
            {{ initials }}
          </span>
          <UserRound v-else class="size-5 text-primary" aria-hidden="true" />
        </Avatar>
      </Button>
    </template>
    <div class="grid gap-1">
      <div v-if="hasIdentity" class="flex items-center gap-3 rounded-xl bg-surface-muted/60 p-2.5">
        <Avatar
          :src="avatarUrl || undefined"
          :alt="primaryIdentity"
          size="default"
          class="size-11 shrink-0 border border-hairline bg-primary/10"
        >
          <span
            v-if="initials"
            class="flex size-full items-center justify-center bg-primary/12 text-sm font-semibold tracking-wide text-primary"
          >
            {{ initials }}
          </span>
          <UserRound v-else class="size-5 text-primary" aria-hidden="true" />
        </Avatar>
        <div class="min-w-0 flex-1 space-y-0.5">
          <p class="truncate font-display text-sm font-semibold text-foreground">{{ primaryIdentity }}</p>
          <p v-if="secondaryEmail" class="truncate text-xs text-muted-foreground">{{ secondaryEmail }}</p>
          <Badge v-if="roleLabel" variant="tone" class="tone-blue mt-1 px-2 py-0.5 text-[0.6875rem]">
            {{ roleLabel }}
          </Badge>
        </div>
      </div>
      <Separator v-if="hasIdentity" class="my-2" />
      <nav :aria-label="labels.accountNav" class="grid gap-0.5">
        <template v-if="portal">
          <RouterLink
            to="/profile"
            :class="linkClass"
            active-class="bg-primary/10 text-primary"
            @click="close"
          >
            <UserRound class="size-4 text-calendar" aria-hidden="true" />
            {{ labels.myProfile }}
          </RouterLink>
          <RouterLink to="/files" :class="linkClass" active-class="bg-primary/10 text-primary" @click="close">
            <FolderOpen class="size-4 text-calendar-pink" aria-hidden="true" />
            {{ labels.myFiles }}
          </RouterLink>
          <RouterLink
            to="/profile/contracts"
            :class="linkClass"
            active-class="bg-primary/10 text-primary"
            @click="close"
          >
            <FileSignature class="size-4 text-calendar-mint" aria-hidden="true" />
            {{ labels.myContracts }}
          </RouterLink>
          <RouterLink
            to="/settings"
            :class="linkClass"
            active-class="bg-primary/10 text-primary"
            @click="close"
          >
            <SlidersHorizontal class="size-4 text-calendar-lilac" aria-hidden="true" />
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
          <SlidersHorizontal class="size-4 text-calendar-lilac" aria-hidden="true" />
          {{ labels.settings }}
        </RouterLink>
      </nav>
      <Separator class="my-2" />
      <div class="grid gap-2 px-1">
        <p class="px-2 text-xs font-semibold tracking-[0.12em] text-muted-foreground uppercase">
          {{ labels.themeLabel }}
        </p>
        <ThemePicker
          :model-value="theme"
          :locale="locale"
          @update:model-value="emit('update:theme', $event)"
        />
        <div class="flex items-center justify-between gap-2 px-1 pt-1">
          <p class="px-1 text-xs font-semibold tracking-[0.12em] text-muted-foreground uppercase">
            {{ labels.languageLabel }}
          </p>
          <ToggleGroup
            type="single"
            :model-value="locale"
            :items="localeChoices"
            :label="labels.languageLabel"
            class="shrink-0"
            item-class="min-h-8 min-w-10 px-2"
            @update:model-value="selectLocale"
          />
        </div>
      </div>
      <Separator class="my-2" />
      <Button
        variant="ghost"
        class="min-h-10 w-full justify-start gap-2.5 rounded-xl px-3 text-danger hover:bg-danger/10 hover:text-danger"
        :disabled="busy"
        @click="handleSignOut"
      >
        <LogOut aria-hidden="true" />
        {{ labels.signOut }}
      </Button>
    </div>
  </Popover>
</template>
