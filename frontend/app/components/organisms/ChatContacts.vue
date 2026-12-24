<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ArrowLeft, MessageSquarePlus } from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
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
      <Button size="icon" variant="ghost" aria-label="Zurück zu den Gesprächen" @click="$emit('close')"
        ><ArrowLeft aria-hidden="true"
      /></Button>
      <h2 class="font-semibold">Direktnachricht</h2>
      <Badge variant="tone" class="tabular-nums">{{ filtered.length }}</Badge>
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
          <Button
            class="h-auto w-full justify-start gap-2 rounded-none p-3"
            variant="ghost"
            :disabled="busy"
            @click="$emit('start', person.id)"
          >
            <MessageSquarePlus aria-hidden="true" /><span class="sr-only">Gespräch öffnen mit </span
            ><span class="min-w-0 flex-1 truncate text-left">{{ person.display_name || 'Kontakt' }}</span>
            <Badge v-if="contactRoleLabel(person.roles)" variant="secondary" class="shrink-0 text-[0.65rem]">
              {{ contactRoleLabel(person.roles) }}
            </Badge>
          </Button>
        </li>
      </ul>
      <InfiniteSentinel v-if="filtered.length > limit" :key="limit" @visible="limit += 50" />
    </template>
  </div>
</template>
