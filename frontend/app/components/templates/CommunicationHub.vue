<script setup lang="ts">
import { computed } from 'vue'
import { useHead } from '#imports'
import PageHeader from '~/components/atoms/PageHeader.vue'
import { useLocale } from '~/composables/useLocale'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { useUnreadNotifications } from '~/composables/useUnreadNotifications'
import { portalCardClass, type Tone } from '~/lib/tones'

const { word } = useLocale()
const { permissions } = usePortalAuth()
const { roles, loaded: rolesLoaded } = useSessionRoles()
const { unreadCount } = useUnreadNotifications()

const canAccessForum = computed(
  () =>
    permissions.value.length > 0 ||
    (rolesLoaded.value &&
      roles.value.some((role) => role !== 'client' && role !== 'participant' && role !== 'guest')),
)
const canAccessAnnouncements = computed(
  () =>
    permissions.value.length > 0 ||
    (rolesLoaded.value && roles.value.some((role) => role !== 'participant' && role !== 'guest')),
)

useHead(() => ({ title: word('Kommunikation', 'Communication') }))

const entries = computed<
  { to: string; title: string; description: string; icon: string; tone: Tone; badge?: number }[]
>(() => {
  const list: {
    to: string
    title: string
    description: string
    icon: string
    tone: Tone
    badge?: number
  }[] = [
    {
      to: '/chat',
      title: word('Chats', 'Chats'),
      description: word('Direktnachrichten und Gruppenchats.', 'Direct messages and group chats.'),
      icon: 'i-lucide-messages-square',
      tone: 'blue',
    },
  ]
  if (canAccessForum.value) {
    list.push({
      to: '/chats/forum',
      title: word('Forum', 'Forum'),
      description: word('Themen diskutieren und Wissen teilen.', 'Discuss topics and share knowledge.'),
      icon: 'i-lucide-message-square-text',
      tone: 'mint',
    })
  }
  if (canAccessAnnouncements.value) {
    list.push({
      to: '/announcements',
      title: word('Ankündigungen', 'Announcements'),
      description: word('Neuigkeiten und wichtige Hinweise.', 'News and important notices.'),
      icon: 'i-lucide-megaphone',
      tone: 'peach',
    })
  }
  list.push({
    to: '/notifications',
    title: word('Benachrichtigungen', 'Notifications'),
    description: word('Deine aktuellen Hinweise und Aufgaben.', 'Your latest alerts and tasks.'),
    icon: 'i-lucide-bell',
    tone: 'lilac',
    badge: unreadCount.value > 0 ? unreadCount.value : undefined,
  })
  return list
})
</script>

<template>
  <section class="grid min-w-0 gap-5">
    <PageHeader
      accent="blue"
      :level="2"
      :title="word('Kommunikation', 'Communication')"
      :description="
        canAccessForum
          ? word(
              'Chats, Forum, Ankündigungen und Benachrichtigungen an einem Ort.',
              'Chats, forum, announcements and notifications in one place.',
            )
          : canAccessAnnouncements
            ? word(
                'Chats, Ankündigungen und Benachrichtigungen an einem Ort.',
                'Chats, announcements and notifications in one place.',
              )
            : word('Chats und Benachrichtigungen an einem Ort.', 'Chats and notifications in one place.')
      "
    >
      <template #actions>
        <UButton
          v-if="canAccessForum"
          color="neutral"
          variant="outline"
          icon="i-lucide-plus"
          class="rounded-full"
          to="/chats/forum?compose=1"
        >
          {{ word('Neues Forenthema', 'New forum topic') }}
        </UButton>
        <UButton
          color="primary"
          variant="soft"
          icon="i-lucide-bell"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          to="/notifications"
        >
          {{ word('Alle Benachrichtigungen', 'All notifications') }}
          <UBadge v-if="unreadCount > 0" color="warning" variant="subtle" class="tabular-nums">{{
            unreadCount
          }}</UBadge>
        </UButton>
      </template>
    </PageHeader>
    <nav
      :aria-label="word('Kommunikation', 'Communication')"
      class="grid gap-3 sm:grid-cols-2"
      :class="
        canAccessForum ? 'xl:grid-cols-4' : canAccessAnnouncements ? 'xl:grid-cols-3' : 'xl:grid-cols-2'
      "
    >
      <NuxtLink
        v-for="entry in entries"
        :key="entry.to"
        :to="entry.to"
        class="rounded-2xl focus-visible:ring-2 focus-visible:ring-primary focus-visible:outline-none"
      >
        <UCard
          :class="[portalCardClass({ accent: entry.tone, interactive: true }), 'h-full']"
          :ui="{ body: 'flex h-full items-start gap-3 p-4 sm:p-4' }"
        >
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
            <UIcon :name="entry.icon" class="size-5" aria-hidden="true" />
          </span>
          <span class="grid min-w-0 flex-1 gap-0.5">
            <span class="flex flex-wrap items-center gap-2">
              <span class="font-display text-base font-semibold tracking-tight">{{ entry.title }}</span>
              <UBadge v-if="entry.badge !== undefined" color="warning" variant="subtle" class="tabular-nums">
                {{ entry.badge }}
              </UBadge>
            </span>
            <span class="text-sm text-muted">{{ entry.description }}</span>
          </span>
        </UCard>
      </NuxtLink>
    </nav>
  </section>
</template>
