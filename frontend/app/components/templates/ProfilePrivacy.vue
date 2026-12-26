<script setup lang="ts">
import { defineAsyncComponent, onMounted, ref, watch } from 'vue'
import type { RequestContext } from '~/lib/scoped-rpc'
import { contactPrivacy, topicPrivacy, type TopicPrivacy, type ContactPrivacy } from '~/lib/profile-privacy'
import { portalCardClass } from '~/lib/tones'
const AccountGdprPanel = defineAsyncComponent(() => import('~/components/templates/AccountGdprPanel.vue'))
const props = defineProps<{ ctx: RequestContext; phone?: string | null }>()
const contact = ref<ContactPrivacy>(),
  topic = ref<TopicPrivacy>(),
  topicSavedVisible = ref<boolean>(),
  busy = ref(false),
  message = ref('')
watch(
  () => props.phone,
  (next) => {
    if (contact.value && next !== undefined && contact.value.phone_number !== (next ?? null)) {
      contact.value = { ...contact.value, phone_number: next ?? null }
    }
  },
)
async function request(kind: 'load' | 'contact' | 'topic') {
  if (busy.value || props.ctx.signal.aborted) return
  busy.value = true
  message.value = ''
  try {
    if (kind === 'load') {
      const [a, b] = await Promise.allSettled([contactPrivacy(props.ctx), topicPrivacy(props.ctx)])
      if (props.ctx.signal.aborted) return
      contact.value = a.status === 'fulfilled' ? a.value : undefined
      topic.value = b.status === 'fulfilled' ? b.value : undefined
      topicSavedVisible.value = topic.value?.visible
      if (!contact.value || !topic.value)
        message.value = 'Ein Teil der Sichtbarkeitseinstellungen ist nicht verfügbar.'
      return
    }
    if (kind === 'contact' && contact.value) {
      const saved = await contactPrivacy(props.ctx, contact.value)
      if (props.ctx.signal.aborted) return
      contact.value = saved
    } else if (kind === 'topic' && topic.value) {
      const saved = await topicPrivacy(props.ctx, topic.value)
      if (props.ctx.signal.aborted) return
      topic.value = saved
      topicSavedVisible.value = saved.visible
    } else return
    message.value = 'Sichtbarkeit gespeichert.'
  } catch {
    if (!props.ctx.signal.aborted)
      message.value = 'Änderung nicht bestätigt. Bitte lade die Einstellungen neu.'
  } finally {
    if (!props.ctx.signal.aborted) busy.value = false
  }
}
onMounted(() => void request('load'))
</script>
<template>
  <div class="grid min-w-0 gap-5">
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
          :disabled="busy || (!topic.can_share && !topicSavedVisible)"
          label="Fachgebiete anzeigen"
          class="min-h-11 items-center"
          @update:model-value="topic.visible = $event === true"
        />
        <UButton
          color="primary"
          variant="solid"
          class="justify-self-start"
          :disabled="busy || (!topic.can_share && (topic.visible || !topicSavedVisible))"
          @click="request('topic')"
          >Fachgebiete speichern</UButton
        >
      </template>
      <p v-if="message" role="status">{{ message }}</p>
    </UCard>
    <AccountGdprPanel :ctx="ctx" />
  </div>
</template>
