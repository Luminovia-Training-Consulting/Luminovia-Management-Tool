<script setup lang="ts">
import { Bell, Megaphone, MessageSquareText, MessagesSquare } from 'lucide-vue-next'
import type { Component } from 'vue'
import { useHead } from '#imports'
import Card from '~/components/ui/Card.vue'
import type { Tone } from '~/lib/tones'

useHead({ title: 'Kommunikation' })
const entries: { to: string; title: string; description: string; icon: Component; tone: Tone }[] = [
  {
    to: '/chat',
    title: 'Chats',
    description: 'Direktnachrichten und Gruppenchats.',
    icon: MessagesSquare,
    tone: 'blue',
  },
  {
    to: '/chats/forum',
    title: 'Forum',
    description: 'Themen diskutieren und Wissen teilen.',
    icon: MessageSquareText,
    tone: 'mint',
  },
  {
    to: '/announcements',
    title: 'Ankündigungen',
    description: 'Neuigkeiten und wichtige Hinweise.',
    icon: Megaphone,
    tone: 'peach',
  },
  {
    to: '/notifications',
    title: 'Benachrichtigungen',
    description: 'Deine aktuellen Hinweise und Aufgaben.',
    icon: Bell,
    tone: 'lilac',
  },
]
</script>

<template>
  <nav aria-label="Kommunikation" class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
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
        <span class="grid min-w-0 gap-0.5">
          <span class="font-display text-base font-semibold tracking-tight">{{ entry.title }}</span>
          <span class="text-sm text-muted-foreground">{{ entry.description }}</span>
        </span>
      </Card>
    </NuxtLink>
  </nav>
</template>
