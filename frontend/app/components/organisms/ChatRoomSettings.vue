<script setup lang="ts">
import { formatChatBodyPreview } from '~/components/molecules/ChatMessageRow.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, inject, ref, watch, type Ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { type RoomChange, type RoomDetails } from '~/lib/chat-management'
import { type ChatRoom, chatTime } from '~/lib/chat-history'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{
  room: ChatRoom
  actor: string
  details: RoomDetails
  order: string[]
  busy: boolean
}>()
const emit = defineEmits<{ apply: [value: RoomChange]; jump: [value: string] }>()
const chatRoomDelete = inject<{
  canDelete: Readonly<Ref<boolean>>
  requestAccess: (room: ChatRoom) => void
  openDelete: (room: ChatRoom) => void
}>('luminovia-chat-room-delete')
watch(
  () => props.room,
  (room) => {
    if (room.kind !== 'dm' && room.kind !== 'general') chatRoomDelete?.requestAccess(room)
  },
  { immediate: true },
)
const title = ref(props.details.settings?.title ?? ''),
  description = ref(props.details.settings?.description ?? ''),
  target = ref(''),
  memberSearch = ref(''),
  availableSearch = ref('')
const filteredMembers = computed(() => {
  const term = memberSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return props.details.members
  return props.details.members.filter((m) => m.display_name.toLocaleLowerCase('de').includes(term))
})
const filteredAvailable = computed(() => {
  const term = availableSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return props.details.available
  return props.details.available.filter((p) => p.display_name.toLocaleLowerCase('de').includes(term))
})
const retentionValue = ref(
  props.details.retention?.hours === null || props.details.retention?.hours === undefined
    ? 'default'
    : String(props.details.retention.hours),
)
const currentRetentionValue = computed(() =>
  props.details.retention?.hours === null || props.details.retention?.hours === undefined
    ? 'default'
    : String(props.details.retention.hours),
)
const confirm = ref<{ label: string; value: RoomChange }>()
watch(
  [() => props.room.id, () => props.details.settings?.title, () => props.details.settings?.description],
  ([roomId, nextTitle, nextDescription], prev) => {
    if (!prev || roomId !== prev[0]) {
      target.value = ''
      memberSearch.value = ''
      availableSearch.value = ''
      confirm.value = undefined
    }
    title.value = nextTitle ?? ''
    description.value = nextDescription ?? ''
  },
)
watch(
  () => props.details.retention,
  (policy) => {
    retentionValue.value =
      policy?.hours === null || policy?.hours === undefined ? 'default' : String(policy.hours)
  },
)
function ask(label: string, value: RoomChange) {
  confirm.value = { label, value }
}
function retentionLabel(hours: number) {
  if (hours === 0) return 'Keine automatische Löschung'
  if (hours === 8) return '8 Stunden'
  if (hours === 168) return '7 Tage'
  if (hours === 336) return '14 Tage'
  return `${hours} Stunden`
}
function saveRetention() {
  const hours = retentionValue.value === 'default' ? null : Number(retentionValue.value)
  ask(
    hours === null
      ? 'Löschfrist für diesen Chat auf die globale Vorgabe zurücksetzen?'
      : `Löschfrist für diesen Chat auf „${retentionLabel(hours)}“ ändern?`,
    { action: 'retention', hours },
  )
}
</script>
<template>
  <div v-if="confirm" class="space-y-4 [overflow-wrap:anywhere]">
    <p>{{ confirm.label }}</p>
    <p v-if="busy" role="status" class="text-sm text-muted-foreground">
      {{ confirm.value.action === 'clear' ? 'Gespräch wird entfernt …' : 'Aktion wird ausgeführt …' }}
    </p>
    <div class="flex flex-wrap gap-2">
      <Button :disabled="busy" @click="emit('apply', confirm.value)">{{
        busy ? (confirm.value.action === 'clear' ? 'Wird entfernt …' : 'Wird ausgeführt …') : 'Bestätigen'
      }}</Button><Button :disabled="busy" variant="outline" @click="confirm = undefined">Abbrechen</Button>
    </div>
  </div>
  <div v-else class="grid min-w-0 gap-4 [overflow-wrap:anywhere]">
    <h3 class="font-semibold">{{ room.title }}</h3>
    <section v-if="details.pins.length" class="space-y-2">
      <h4 class="font-medium">Angeheftete Nachrichten</h4>
      <Button
        v-for="pin in details.pins"
        :key="pin.id"
        variant="outline"
        class="w-full justify-start"
        @click="emit('jump', pin.id)"
        ><span class="truncate"
          >{{ pin.sender_name }} · {{ chatTime(pin.created_at) }} ·
          {{ formatChatBodyPreview(pin.body) }}</span
        ></Button
      >
    </section>
    <div v-if="room.pinned && order.length > 1" class="flex flex-wrap gap-1">
      <Button
        v-for="direction in ['up', 'down'] as const"
        :key="direction"
        variant="outline"
        size="sm"
        :disabled="busy || !order[order.indexOf(room.id) + (direction === 'up' ? -1 : 1)]"
        @click="emit('apply', { action: 'move', direction })"
        >{{ direction === 'up' ? 'Weiter nach oben' : 'Weiter nach unten' }}</Button
      >
    </div>
    <template v-if="details.settings">
      <form
        v-if="details.manager"
        class="grid gap-3"
        @submit.prevent="emit('apply', { action: 'save', title, description })"
      >
        <label class="grid gap-1 text-sm font-medium"
          >Name<Input v-model="title" maxlength="120" required
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Beschreibung<Textarea v-model="description" maxlength="2000"
        /></label>
        <Button :disabled="busy || !title.trim()" type="submit">Gruppe speichern</Button>
      </form>
      <p v-else class="whitespace-pre-wrap">{{ details.settings.description }}</p>
    </template>
    <section v-if="details.retention" class="grid gap-2 border-t pt-3">
      <label class="grid gap-1 text-sm font-medium">
        Löschfrist für diesen Chat
        <Select v-model="retentionValue" :disabled="busy || !details.retention.can_edit">
          <option value="default">
            Globale Vorgabe ({{ retentionLabel(details.retention.default_hours) }})
          </option>
          <option value="0">Keine automatische Löschung</option>
          <option value="8">8 Stunden</option>
          <option value="168">7 Tage</option>
          <option value="336">14 Tage</option>
        </Select>
      </label>
      <Button
        v-if="details.retention.can_edit && retentionValue !== currentRetentionValue"
        variant="outline"
        size="sm"
        class="justify-self-start"
        :disabled="busy"
        @click="saveRetention"
      >
        Löschfrist speichern
      </Button>
    </section>
    <template v-if="room.kind === 'topic'">
      <p>{{ details.strict ? 'Beitritt nur auf Einladung' : 'Direktes Hinzufügen möglich' }}</p>
      <Button
        v-if="details.owned"
        variant="outline"
        :disabled="busy"
        @click="
          ask(details.strict ? 'Direktes Hinzufügen erlauben?' : 'Beitritt auf Einladungen beschränken?', {
            action: 'strict',
          })
        "
        >{{ details.strict ? 'Direktes Hinzufügen erlauben' : 'Nur Einladungen erlauben' }}</Button
      >
    </template>
    <Disclosure v-if="details.members.length">
      <template #summary>Mitglieder ({{ details.members.length }})</template>
      <SearchField
        v-if="details.members.length > 5"
        v-model="memberSearch"
        label="Mitglieder filtern"
        placeholder="Mitglied suchen"
        class="mt-2"
      />
      <p v-if="!filteredMembers.length" class="mt-2 text-xs text-muted-foreground">
        Keine passenden Mitglieder.
      </p>
      <div
        v-for="member in filteredMembers"
        :key="member.user_id"
        class="list-row-virtual mt-3 space-y-2 border-t pt-2"
      >
        <p>{{ member.display_name }} {{ room.owner_id === member.user_id ? '· Gruppenleitung' : '' }}</p>
        <div
          v-if="
            details.manager &&
            room.owner_id !== member.user_id &&
            (room.kind === 'participant_course' || actor !== member.user_id)
          "
          class="flex flex-wrap gap-2"
        >
          <Button
            v-if="details.owned"
            variant="outline"
            size="sm"
            @click="
              ask('Gruppenleitung übertragen an ' + member.display_name + '?', {
                action: 'transfer',
                id: member.user_id,
              })
            "
            >Leitung übertragen</Button
          >
          <Button
            v-if="room.kind === 'participant_course'"
            v-for="independent in [true, false]"
            :key="String(independent)"
            size="sm"
            variant="outline"
            @click="
              ask(
                member.display_name +
                  (independent ? ' unabhängig zulassen?' : ' nur über Auftrag oder Einschreibung zulassen?'),
                { action: 'origin', id: member.user_id, independent },
              )
            "
            >{{ independent ? 'Unabhängiger Zugang' : 'Nur über Zuweisung' }}</Button
          >
          <Button
            size="sm"
            variant="outline"
            @click="
              ask(member.display_name + ' aus der Gruppe entfernen?', {
                action: 'remove',
                id: member.user_id,
              })
            "
            >Entfernen</Button
          >
        </div>
      </div>
    </Disclosure>
    <template v-if="details.available.length">
      <SearchField
        v-if="details.available.length > 5"
        v-model="availableSearch"
        label="Verfügbare Personen filtern"
        placeholder="Person suchen"
      />
      <label class="grid gap-1 text-sm font-medium"
        >Person auswählen<Select v-model="target"
          ><option value="">Bitte auswählen</option>
          <option v-for="person in filteredAvailable" :key="person.id" :value="person.id">
            {{ person.display_name }}
          </option></Select
        ></label
      >
      <div class="flex flex-wrap gap-2">
        <Button
          v-if="details.owned"
          :disabled="busy || !target"
          @click="ask('Einladung senden?', { action: 'invite', id: target })"
          >Einladen</Button
        >
        <Button
          v-if="!details.strict"
          variant="outline"
          :disabled="busy || !target"
          @click="ask('Person direkt hinzufügen?', { action: 'add', id: target })"
          >Hinzufügen</Button
        >
      </div>
    </template>
    <div
      v-for="invite in details.invites"
      :key="invite.id"
      class="flex flex-wrap items-center justify-between gap-2"
    >
      {{ invite.invitee_name
      }}<Button
        size="sm"
        variant="outline"
        @click="
          ask('Einladung für ' + invite.invitee_name + ' zurückziehen?', { action: 'revoke', id: invite.id })
        "
        >Einladung zurückziehen</Button
      >
    </div>
    <Button
      v-if="room.kind === 'topic' && !details.owned && details.members.some((m) => m.user_id === actor)"
      variant="outline"
      @click="ask('Gruppe verlassen?', { action: 'leave' })"
      >Gruppe verlassen</Button
    >
    <Button
      variant="destructive"
      :disabled="busy"
      @click="ask('Gespräch und bisherige Nachrichten nur für dich entfernen?', { action: 'clear' })"
      >Gespräch für mich entfernen</Button
    >
    <Button
      v-if="room.kind !== 'dm' && room.kind !== 'general' && chatRoomDelete?.canDelete.value"
      variant="destructive"
      :disabled="busy"
      @click="chatRoomDelete.openDelete(room)"
      >Chatraum endgültig löschen</Button
    >
  </div>
</template>
