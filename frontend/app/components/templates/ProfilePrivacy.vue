<script setup lang="ts">
import { onMounted, ref } from 'vue'
import type { RequestContext } from '~/lib/scoped-rpc'
import { contactPrivacy, topicPrivacy, type TopicPrivacy, type ContactPrivacy } from '~/lib/profile-privacy'
import { portalCardClass } from '~/lib/tones'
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
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-3' }">
    <h2 class="font-display text-lg font-semibold tracking-tight">Sichtbarkeit im Verzeichnis</h2>
    <UButton
      color="neutral"
      variant="outline"
      class="justify-self-start"
      :disabled="busy"
      @click="request('load')"
      >Neu laden</UButton
    >
    <template v-if="contact">
      <p class="text-sm break-all">
        {{ [contact.email_address, contact.phone_number].filter(Boolean).join(' · ') }}
      </p>
      <UCheckbox
        :model-value="contact.email_visible"
        :disabled="busy || !contact.can_share"
        label="E-Mail-Adresse anzeigen"
        class="min-h-11 items-center"
        @update:model-value="contact.email_visible = $event === true"
      />
      <UCheckbox
        :model-value="contact.phone_visible"
        :disabled="busy || !contact.can_share"
        label="Telefonnummer anzeigen"
        class="min-h-11 items-center"
        @update:model-value="contact.phone_visible = $event === true"
      />
      <UButton
        color="primary"
        variant="solid"
        class="justify-self-start"
        :disabled="busy || !contact.can_share"
        @click="request('contact')"
        >Kontaktfreigabe speichern</UButton
      >
    </template>
    <template v-if="topic">
      <UCheckbox
        :model-value="topic.visible"
        :disabled="busy || (!topic.can_share && !topic.visible)"
        label="Fachgebiete anzeigen"
        class="min-h-11 items-center"
        @update:model-value="topic.visible = $event === true"
      />
      <UButton
        color="primary"
        variant="solid"
        class="justify-self-start"
        :disabled="busy || (!topic.can_share && topic.visible)"
        @click="request('topic')"
        >Fachgebiete speichern</UButton
      >
    </template>
    <p v-if="message" role="status">{{ message }}</p>
  </UCard>
</template>
