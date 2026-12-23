<script setup lang="ts">
import { onMounted, ref } from 'vue'
import type { RequestContext } from '~/lib/scoped-rpc'
import { contactPrivacy, topicPrivacy, type TopicPrivacy, type ContactPrivacy } from '~/lib/profile-privacy'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Card from '~/components/ui/Card.vue'
const { ctx } = defineProps<{ ctx: RequestContext }>()
const contact = ref<ContactPrivacy>(),
  topic = ref<TopicPrivacy>(),
  busy = ref(false),
  message = ref('')
async function request(kind: 'load' | 'contact' | 'topic') {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  message.value = ''
  try {
    if (kind === 'load') {
      const [a, b] = await Promise.allSettled([contactPrivacy(ctx), topicPrivacy(ctx)])
      contact.value = a.status === 'fulfilled' ? a.value : undefined
      topic.value = b.status === 'fulfilled' ? b.value : undefined
      if (!contact.value || !topic.value)
        message.value = 'Ein Teil der Sichtbarkeitseinstellungen ist nicht verfügbar.'
      return
    }
    if (kind === 'contact' && contact.value) contact.value = await contactPrivacy(ctx, contact.value)
    else if (kind === 'topic' && topic.value) topic.value = await topicPrivacy(ctx, topic.value)
    else return
    message.value = 'Sichtbarkeit gespeichert.'
  } catch {
    message.value = 'Änderung nicht bestätigt. Bitte lade die Einstellungen neu.'
  } finally {
    busy.value = false
  }
}
onMounted(() => void request('load'))
</script>
<template>
  <Card accent="mint" class="grid min-w-0 gap-3 rounded-2xl p-5">
    <h2 class="font-display text-lg font-semibold tracking-tight">Sichtbarkeit im Verzeichnis</h2>
    <Button variant="outline" class="justify-self-start" :disabled="busy" @click="request('load')">{{
      'Neu laden'
    }}</Button>
    <template v-if="contact">
      <p class="text-sm break-all">
        {{ [contact.email_address, contact.phone_number].filter(Boolean).join(' · ') }}
      </p>
      <Checkbox v-model="contact.email_visible" :disabled="busy || !contact.can_share"
        >E-Mail-Adresse anzeigen</Checkbox
      >
      <Checkbox v-model="contact.phone_visible" :disabled="busy || !contact.can_share"
        >Telefonnummer anzeigen</Checkbox
      >
      <Button class="justify-self-start" :disabled="busy || !contact.can_share" @click="request('contact')"
        >Kontaktfreigabe speichern</Button
      >
    </template>
    <template v-if="topic">
      <Checkbox v-model="topic.visible" :disabled="busy || (!topic.can_share && !topic.visible)"
        >Fachgebiete anzeigen</Checkbox
      >
      <Button
        class="justify-self-start"
        :disabled="busy || (!topic.can_share && topic.visible)"
        @click="request('topic')"
        >Fachgebiete speichern</Button
      >
    </template>
    <p v-if="message" role="status">{{ message }}</p>
  </Card>
</template>
