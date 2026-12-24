<script setup lang="ts">
import { Bell, Megaphone, MessageSquareText, MessagesSquare, Plus } from 'lucide-vue-next'
import { computed, type Component } from 'vue'
import { useHead } from '#imports'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useLocale } from '~/composables/useLocale'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { useUnreadNotifications } from '~/composables/useUnreadNotifications'
import type { Tone } from '~/lib/tones'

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

useHead(() => ({ title: word('Kommunikation', 'Communication') }))

const entries = computed<
  { to: string; title: string; description: string; icon: Component; tone: Tone; badge?: number }[]
>(() => {
  const list: {
    to: string
    title: string
    description: string
    icon: Component
    tone: Tone
    badge?: number
  }[] = [
    {
      to: '/chat',
      title: word('Chats', 'Chats'),
      description: word('Direktnachrichten und Gruppenchats.', 'Direct messages and group chats.'),
      icon: MessagesSquare,
      tone: 'blue',
    },
  ]
  if (canAccessForum.value) {
    list.push({
      to: '/chats/forum',
      title: word('Forum', 'Forum'),
      description: word('Themen diskutieren und Wissen teilen.', 'Discuss topics and share knowledge.'),
      icon: MessageSquareText,
      tone: 'mint',
    })
  }
  list.push(
    {
      to: '/announcements',
      title: word('Ankündigungen', 'Announcements'),
      description: word('Neuigkeiten und wichtige Hinweise.', 'News and important notices.'),
      icon: Megaphone,
      tone: 'peach',
    },
    {
      to: '/notifications',
      title: word('Benachrichtigungen', 'Notifications'),
      description: word('Deine aktuellen Hinweise und Aufgaben.', 'Your latest alerts and tasks.'),
      icon: Bell,
      tone: 'lilac',
      badge: unreadCount.value > 0 ? unreadCount.value : undefined,
    },
  )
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
          : word(
              'Chats, Ankündigungen und Benachrichtigungen an einem Ort.',
              'Chats, announcements and notifications in one place.',
            )
      "
    >
      <template #actions>
        <Button v-if="canAccessForum" variant="outline" shape="pill" as-child>
          <NuxtLink to="/chats/forum?compose=1">
            <Plus class="size-4" aria-hidden="true" />
            {{ word('Neues Forenthema', 'New forum topic') }}
          </NuxtLink>
        </Button>
        <Button variant="tinted" shape="pill" as-child>
          <NuxtLink to="/notifications">
            <Bell class="size-4" aria-hidden="true" />
            {{ word('Alle Benachrichtigungen', 'All notifications') }}
            <Badge v-if="unreadCount > 0" variant="warning" class="tabular-nums">{{ unreadCount }}</Badge>
          </NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <nav
      :aria-label="word('Kommunikation', 'Communication')"
      class="grid gap-3 sm:grid-cols-2"
      :class="canAccessForum ? 'xl:grid-cols-4' : 'xl:grid-cols-3'"
    >
      <NuxtLink
        v-for="entry in entries"
        :key="entry.to"
        :to="entry.to"
        class="rounded-2xl focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
      >
        <Card :accent="entry.tone" interactive class="flex h-full items-start gap-3 rounded-2xl p-4">
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
            <component :is="entry.icon" class="size-5" aria-hidden="true" />
          </span>
          <span class="grid min-w-0 flex-1 gap-0.5">
            <span class="flex flex-wrap items-center gap-2">
              <span class="font-display text-base font-semibold tracking-tight">{{ entry.title }}</span>
              <Badge v-if="entry.badge !== undefined" variant="warning" class="tabular-nums">
                {{ entry.badge }}
              </Badge>
            </span>
            <span class="text-sm text-muted-foreground">{{ entry.description }}</span>
          </span>
        </Card>
      </NuxtLink>
    </nav>
  </section>
</template>
