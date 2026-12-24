<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { ChatContact } from '~/lib/chat-portal'
import type { ChatError } from '~/lib/chat-history'
import { deCollator } from '~/lib/format-cache'

const props = defineProps<{ people: ChatContact[]; target?: string; busy: boolean; failure?: ChatError }>()
defineEmits<{ close: []; retry: []; start: [id: string] }>()
const roleLabels: Record<string, string> = {
  owner: 'Inhaber',
  admin: 'Admin',
  management: 'Leitung',
  senior_lecturer: 'Senior-Dozierend',
  lecturer: 'Dozierend',
  client: 'Kunde',
  participant: 'Teilnehmend',
  guest: 'Gast',
}
function contactRoleLabel(roles?: readonly string[]): string {
  if (!roles?.length) return ''
  for (const key of [
    'owner',
    'admin',
    'management',
    'senior_lecturer',
    'lecturer',
    'client',
    'participant',
    'guest',
  ]) {
    if (roles.includes(key)) return roleLabels[key] ?? ''
  }
  return ''
}
const search = ref('')
const limit = ref(50)
const filtered = computed(() =>
  props.people
    .filter((person) =>
      props.target !== undefined
        ? person.id === props.target
        : person.display_name.toLocaleLowerCase('de').includes(search.value.trim().toLocaleLowerCase('de')),
    )
    .sort((a, b) => deCollator.compare(a.display_name || 'Kontakt', b.display_name || 'Kontakt')),
)
watch(search, () => (limit.value = 50))
</script>
<template>
  <header class="space-y-3 border-b p-3">
    <div class="flex items-center gap-2">
      <UButton
        size="md"
        square
        color="neutral"
        variant="ghost"
        icon="i-lucide-arrow-left"
        aria-label="Zurück zu den Gesprächen"
        @click="$emit('close')"
      />
      <h2 class="font-semibold">Direktnachricht</h2>
      <UBadge
        color="primary"
        variant="subtle"
        class="bg-tone/15 text-tone ring-1 ring-inset ring-tone/30 tabular-nums"
        >{{ filtered.length }}</UBadge
      >
    </div>
    <SearchField
      v-if="target === undefined"
      v-model="search"
      label="Kontakte durchsuchen"
      placeholder="Namen suchen"
    />
  </header>
  <div class="min-h-0 flex-1 overflow-y-auto">
    <AsyncState v-if="failure" :state="failure" @retry="$emit('retry')" />
    <AsyncState v-else-if="busy && !people.length" state="loading" />
    <AsyncState v-else-if="!filtered.length" state="empty" message="Kein verfügbarer Kontakt." />
    <template v-else>
      <ul class="divide-y">
        <li v-for="person in filtered.slice(0, limit)" :key="person.id" class="list-row-virtual">
          <UButton
            class="h-auto w-full justify-start gap-2 rounded-none p-3"
            color="neutral"
            variant="ghost"
            :disabled="busy"
            @click="$emit('start', person.id)"
          >
            <UIcon name="i-lucide-message-square-plus" class="size-4 shrink-0" aria-hidden="true" />
            <span class="sr-only">Gespräch öffnen mit </span>
            <span class="min-w-0 flex-1 truncate text-left">{{ person.display_name || 'Kontakt' }}</span>
            <UBadge
              v-if="contactRoleLabel(person.roles)"
              color="neutral"
              variant="soft"
              class="shrink-0 text-[0.65rem]"
            >
              {{ contactRoleLabel(person.roles) }}
            </UBadge>
          </UButton>
        </li>
      </ul>
      <InfiniteSentinel v-if="filtered.length > limit" :key="limit" @visible="limit += 50" />
    </template>
  </div>
</template>
