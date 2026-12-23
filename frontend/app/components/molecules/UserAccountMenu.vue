<script setup lang="ts">
import { FileSignature, FolderOpen, LogOut, SlidersHorizontal, UserRound } from 'lucide-vue-next'
import { ref } from 'vue'
import { RouterLink } from 'vue-router'
import ThemePicker from '~/components/atoms/ThemePicker.vue'
import Avatar from '~/components/ui/Avatar.vue'
import Button from '~/components/ui/Button.vue'
import Popover from '~/components/ui/Popover.vue'
import Separator from '~/components/ui/Separator.vue'

type Theme = 'light' | 'dark' | 'system'

defineProps<{
  logo?: string
  theme: Theme
  portal: boolean
  busy?: boolean
}>()

const emit = defineEmits<{
  'update:theme': [value: Theme]
  signOut: []
}>()

const open = ref(false)
const linkClass =
  'flex min-h-10 w-full items-center gap-2.5 rounded-xl px-3 py-2 text-sm font-medium text-foreground transition-colors hover:bg-surface-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none'

function close() {
  open.value = false
}
function handleSignOut() {
  open.value = false
  emit('signOut')
}
</script>

<template>
  <Popover v-model:open="open" align="end" class="w-72 rounded-2xl p-3">
    <template #trigger>
      <Button
        variant="ghost"
        size="icon"
        shape="pill"
        class="size-11 rounded-full p-0 hover:ring-2 hover:ring-primary/40"
        aria-label="Konto und Einstellungen"
        title="Konto und Einstellungen"
      >
        <Avatar :src="logo" size="default" class="size-10 border-2 border-primary/40 bg-white">
          <UserRound class="size-5 text-primary" aria-hidden="true" />
        </Avatar>
      </Button>
    </template>
    <div class="grid gap-1">
      <nav aria-label="Konto" class="grid gap-0.5">
        <template v-if="portal">
          <RouterLink to="/profile" :class="linkClass" @click="close">
            <UserRound class="size-4 text-calendar" aria-hidden="true" />
            Mein Profil
          </RouterLink>
          <RouterLink to="/files" :class="linkClass" @click="close">
            <FolderOpen class="size-4 text-calendar-pink" aria-hidden="true" />
            Meine Dateien
          </RouterLink>
          <RouterLink to="/profile/contracts" :class="linkClass" @click="close">
            <FileSignature class="size-4 text-calendar-mint" aria-hidden="true" />
            Meine Verträge
          </RouterLink>
          <RouterLink to="/settings" :class="linkClass" @click="close">
            <SlidersHorizontal class="size-4 text-calendar-lilac" aria-hidden="true" />
            Persönliche Einstellungen
          </RouterLink>
        </template>
        <RouterLink v-else to="/settings" :class="linkClass" @click="close">
          <SlidersHorizontal class="size-4 text-calendar-lilac" aria-hidden="true" />
          Einstellungen
        </RouterLink>
      </nav>
      <Separator class="my-2" />
      <div class="grid gap-2 px-1">
        <p class="px-2 text-xs font-semibold tracking-[0.12em] text-muted-foreground uppercase">Farbschema</p>
        <ThemePicker :model-value="theme" @update:model-value="emit('update:theme', $event)" />
      </div>
      <Separator class="my-2" />
      <Button
        variant="ghost"
        class="min-h-10 w-full justify-start gap-2.5 rounded-xl px-3 text-danger hover:bg-danger/10 hover:text-danger"
        :disabled="busy"
        @click="handleSignOut"
      >
        <LogOut aria-hidden="true" />
        Abmelden
      </Button>
    </div>
  </Popover>
</template>
