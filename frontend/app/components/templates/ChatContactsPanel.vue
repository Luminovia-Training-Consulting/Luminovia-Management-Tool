<script setup lang="ts">
import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import ChatContacts from '~/components/organisms/ChatContacts.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { chatError, type ChatError } from '~/lib/chat-history'
import { chatContacts, startConversation, type ChatContact } from '~/lib/chat-portal'

const props = defineProps<{
  actor: string
  scope: string
  target?: string
}>()

const emit = defineEmits<{
  started: [roomId: string]
  close: []
}>()

const client = usePortal()
const { session } = usePortalAuth()

const contacts = shallowRef<ChatContact[]>([])
const busy = ref(false)
const failure = ref<ChatError>()
let request: AbortController | undefined

async function loadOrStart(id?: string) {
  const owner = session.value
  if (!owner || !client || !props.actor || (id && busy.value)) return
  request?.abort()
  request = new AbortController()
  const { signal } = request
  const ctx = { client, session: owner, signal }
  busy.value = true
  failure.value = undefined
  try {
    if (id) {
      const room = await startConversation(ctx, contacts.value, id)
      if (!signal.aborted) emit('started', room)
    } else {
      const list = await chatContacts(ctx)
      if (!signal.aborted) contacts.value = list
    }
  } catch (error) {
    if (!signal.aborted) failure.value = chatError(error)
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

watch(
  [() => props.scope, () => props.target],
  () => {
    contacts.value = []
    void loadOrStart()
  },
  { immediate: true, flush: 'sync' },
)
onScopeDispose(() => request?.abort())
</script>

<template>
  <ChatContacts
    :people="contacts"
    :target="target"
    :busy="busy"
    :failure="failure"
    @retry="loadOrStart()"
    @start="loadOrStart"
    @close="$emit('close')"
  />
</template>
