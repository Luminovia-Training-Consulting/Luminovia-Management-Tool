<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute, useRuntimeConfig, useRouter } from '#app'
import {
  Bell,
  BookOpen,
  CalendarDays,
  LayoutDashboard,
  LogOut,
  Users,
  MessagesSquare,
  BriefcaseBusiness,
  UserRound,
  Wallet,
  Files,
  ClipboardCheck,
  Building2,
} from 'lucide-vue-next'
import AppShell from '~/components/organisms/AppShell.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useTheme } from '~/composables/useTheme'
import { usePortalAuth } from '~/composables/usePortalAuth'
const theme = useTheme()
const { authenticated, session, ready, signOut, busy, permissions } = usePortalAuth()
const route = useRoute()
const mobile = ref(false)
const collapsed = ref(false)
const build = useRuntimeConfig().public.buildId
const router = useRouter()
const sections = [
  {
    label: 'Arbeitsbereich',
    items: [
      { to: '/', label: 'Übersicht', icon: LayoutDashboard },
      { to: '/calendar', label: 'Kalender', icon: CalendarDays },
      { to: '/courses', label: 'Kurse', icon: BookOpen },
      { to: '/templates', label: 'Vorlagen', icon: Files },
      { to: '/jobs', label: 'Stellenbörse', icon: BriefcaseBusiness },
      { to: '/notifications', label: 'Benachrichtigungen', icon: Bell },
      { to: '/chat', label: 'Chats', icon: MessagesSquare },
    ],
  },
  {
    label: 'Verwaltung',
    items: [
      { to: '/people', label: 'Personen', icon: Users },
      { to: '/companies', label: 'Unternehmen', icon: Building2 },
      { to: '/orders', label: 'Bestätigte Aufträge', icon: ClipboardCheck },
      { to: '/finance', label: 'Finanzen', icon: Wallet },
      { to: '/profile', label: 'Mein Profil', icon: UserRound },
    ],
  },
]
const routes = new Set(router.getRoutes().map((r) => r.path))
const groups = computed(() =>
  sections.map((group) => ({
    ...group,
    items: group.items
      .filter((link) => routes.has(link.to))
      .filter((link) => link.to !== '/companies' || permissions.value.includes('organisations.manage'))
      .map((link) => ({ ...link, active: link.to === route.path })),
  })),
)
const title = computed(
  () => groups.value.flatMap((g) => g.items).find((link) => link.active)?.label ?? 'Luminovia',
)
</script>
<template>
  <NuxtPage v-if="route.path === '/login' || route.path === '/auth/callback'" />
  <AppShell
    v-else-if="ready && authenticated"
    v-model:theme="theme"
    v-model:collapsed="collapsed"
    v-model:mobile-open="mobile"
    :groups="groups"
    :title="title"
    :build="build"
  >
    <template #user
      ><Button
        variant="ghost"
        size="icon"
        aria-label="Abmelden"
        title="Abmelden"
        :disabled="busy"
        @click="signOut()"
        ><LogOut aria-hidden="true" /></Button
    ></template>
    <NuxtPage :key="session?.user.id" />
  </AppShell>
  <AsyncState v-else state="loading" />
</template>
