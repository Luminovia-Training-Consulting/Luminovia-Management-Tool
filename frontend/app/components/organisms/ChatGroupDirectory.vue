<script setup lang="ts">
import { ref } from 'vue'
import type { ChatGroups, GroupChange } from '~/lib/chat-management'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
defineProps<{ data: ChatGroups; busy: boolean }>()
defineEmits<{ apply: [value: GroupChange] }>()
const title = ref(''),
  people = ref<string[]>([]),
  strict = ref(true)
function toggle(id: string) {
  people.value = people.value.includes(id) ? people.value.filter((p) => p !== id) : [...people.value, id]
}
</script>
<template>
  <div class="grid gap-4">
    <Button
      v-if="data.lounge"
      variant="outline"
      :disabled="busy"
      @click="$emit('apply', { action: 'lounge' })"
      >Allgemeinen Chat öffnen</Button
    >
    <section class="space-y-3">
      <h3 class="font-medium">Einladungen</h3>
      <p v-if="!data.inbox.length" class="text-sm text-muted-foreground">Keine offenen Einladungen.</p>
      <article
        v-for="row in data.inbox"
        :key="row.id"
        class="space-y-2 rounded-lg border p-3 [overflow-wrap:anywhere]"
      >
        <p>{{ row.title }} · {{ row.inviter_name }}</p>
        <div class="flex flex-wrap gap-2">
          <Button :disabled="busy" @click="$emit('apply', { action: 'respond', id: row.id, accept: true })"
            >Annehmen</Button
          ><Button
            variant="outline"
            :disabled="busy"
            @click="$emit('apply', { action: 'respond', id: row.id, accept: false })"
            >Ablehnen</Button
          >
        </div>
      </article>
    </section>
    <form v-if="data.canCreate" @submit.prevent="$emit('apply', { action: 'create', title, people, strict })">
      <fieldset :disabled="busy" class="grid min-w-0 gap-3">
        <legend class="mb-2 font-semibold">Neue Themengruppe</legend>
        <label>Gruppenname<Input v-model="title" required maxlength="120" /></label>
        <Button :aria-pressed="strict" variant="outline" @click="strict = !strict">{{
          strict ? 'Nur auf Einladung' : 'Direkte Mitgliedschaft'
        }}</Button>
        <p>{{ strict ? 'Personen einladen' : 'Personen direkt hinzufügen' }} · {{ people.length }}/60</p>
        <div class="flex max-h-60 flex-wrap gap-2 overflow-auto">
          <Button
            v-for="person in data.people"
            :key="person.id"
            :aria-pressed="people.includes(person.id)"
            :disabled="people.length >= 60 && !people.includes(person.id)"
            :variant="people.includes(person.id) ? 'default' : 'outline'"
            size="sm"
            class="max-w-full"
            @click="toggle(person.id)"
            ><span class="truncate">{{ person.display_name }}</span></Button
          >
        </div>
        <Button type="submit" :disabled="busy || !title.trim()">{{
          strict && people.length ? 'Gruppe erstellen und einladen' : 'Gruppe erstellen'
        }}</Button>
      </fieldset>
    </form>
  </div>
</template>
