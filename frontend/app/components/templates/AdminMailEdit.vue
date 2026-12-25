<script setup lang="ts">
import { ref } from 'vue'
import type { AdminContext } from '~/lib/admin'
import {
  availableProtocols,
  transportDraft,
  mailPayload,
  saveMail,
  type MailConfig,
  type MailDraft,
  type Protocol,
} from '~/lib/admin-mail'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{ ctx: AdminContext; config: MailConfig }>()
const protocols = availableProtocols(props.ctx)
const emit = defineEmits<{ close: []; saved: []; busy: [active: boolean] }>()
const securityItems: Array<{ label: string; value: 'implicit_tls' | 'starttls' }> = [
  { label: 'TLS', value: 'implicit_tls' },
  { label: 'STARTTLS', value: 'starttls' },
]
const draft = ref<MailDraft>({
  smtp: transportDraft(props.config, 'smtp'),
  imap: transportDraft(props.config, 'imap'),
})
const showPassword = ref<Record<Protocol, boolean>>({ smtp: false, imap: false })
const review = ref(false)
const busy = ref(false)
const message = ref('')

function onSecurityChange(name: Protocol, value: unknown) {
  if (value !== 'implicit_tls' && value !== 'starttls') return
  const currentPort = draft.value[name].port.trim()
  const suggested =
    name === 'smtp' ? { implicit_tls: '465', starttls: '587' } : { implicit_tls: '993', starttls: '143' }
  const defaultPorts = Object.values(suggested)
  if (!currentPort || defaultPorts.includes(currentPort)) {
    draft.value[name].port = suggested[value]
  }
}

async function save() {
  if (busy.value) return
  message.value = ''
  if (!review.value) {
    try {
      mailPayload(props.config, draft.value, !!props.ctx.academy)
      review.value = true
    } catch (cause) {
      message.value =
        cause instanceof Error && cause.message === 'credentials'
          ? 'Bitte beide Zugangsdaten angeben. Bei einem Serverwechsel sind neue Zugangsdaten erforderlich.'
          : 'Prüfe Server, Absender und Port.'
    }
    return
  }
  busy.value = true
  emit('busy', true)
  try {
    await saveMail(props.ctx, props.config, draft.value)
    for (const name of protocols) {
      draft.value[name].password = draft.value[name].username = ''
      showPassword.value[name] = false
    }
    if (!props.ctx.signal.aborted) emit('saved')
  } catch {
    message.value = 'Speichern nicht bestätigt. Bitte Einstellungen und aktuellen Versionsstand prüfen.'
  } finally {
    busy.value = review.value = false
    emit('busy', false)
  }
}
</script>
<template>
  <form class="grid min-w-0 gap-4" autocomplete="off" @submit.prevent="save">
    <div class="grid min-w-0 gap-3 lg:grid-cols-2">
      <UCard
        v-for="name in protocols"
        :key="name"
        :class="portalCardClass({ accent: 'lilac' })"
        :ui="{ body: 'grid min-w-0 content-start gap-3 p-4 text-sm' }"
      >
        <strong class="font-display text-base font-semibold">{{ name.toUpperCase() }}</strong>
        <p v-if="review" class="tabular-nums wrap-anywhere">
          {{
            draft[name].enabled
              ? draft[name].host + ' · ' + draft[name].port + ' · ' + draft[name].security
              : 'Deaktiviert'
          }}
          {{ draft[name].password ? '· Zugangsdaten ersetzen' : '' }}
        </p>
        <template v-else>
          <UButton
            type="button"
            :color="draft[name].enabled ? 'primary' : 'neutral'"
            :variant="draft[name].enabled ? 'soft' : 'outline'"
            class="justify-self-start rounded-full"
            :aria-pressed="draft[name].enabled"
            @click="draft[name].enabled = !draft[name].enabled"
            >{{ draft[name].enabled ? 'Aktiv' : 'Inaktiv' }}</UButton
          >
          <template v-if="draft[name].enabled">
            <label class="grid gap-1 text-sm font-medium"
              >Server<UInput v-model="draft[name].host" required maxlength="253"
            /></label>
            <label class="grid gap-1 text-sm font-medium"
              >Verschlüsselung<USelect
                v-model="draft[name].security"
                :items="securityItems"
                value-key="value"
                label-key="label"
                class="w-full"
                @update:model-value="onSecurityChange(name, $event)"
            /></label>
            <label class="grid gap-1 text-sm font-medium"
              >Port<UInput v-model="draft[name].port" inputmode="numeric" pattern="[0-9]{1,5}" required
            /></label>
            <template v-if="name === 'smtp'">
              <label class="grid gap-1 text-sm font-medium"
                >Absendername<UInput v-model="draft.smtp.sender_name" maxlength="120" required
              /></label>
              <label class="grid gap-1 text-sm font-medium"
                >Absenderadresse<UInput v-model="draft.smtp.sender_email" type="email" required
              /></label>
            </template>
            <p v-if="config[name].credentials_configured" class="text-muted">
              Beide Felder leer lassen, um die Zugangsdaten beizubehalten.
            </p>
            <label class="grid gap-1 text-sm font-medium"
              >Benutzername<UInput v-model="draft[name].username" autocomplete="off" maxlength="254"
            /></label>
            <div class="grid gap-1 text-sm font-medium">
              <label :for="`mail-password-${name}`">Passwort</label>
              <div class="flex items-center gap-2">
                <UInput
                  :id="`mail-password-${name}`"
                  v-model="draft[name].password"
                  class="min-w-0 flex-1"
                  autocomplete="new-password"
                  :type="showPassword[name] ? 'text' : 'password'"
                  maxlength="1024"
                />
                <UButton
                  type="button"
                  square
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :icon="showPassword[name] ? 'i-lucide-eye-off' : 'i-lucide-eye'"
                  :aria-label="
                    showPassword[name]
                      ? `${name.toUpperCase()}-Passwort verbergen`
                      : `${name.toUpperCase()}-Passwort anzeigen`
                  "
                  :aria-pressed="showPassword[name]"
                  @click="showPassword[name] = !showPassword[name]"
                />
              </div>
            </div>
          </template>
        </template>
      </UCard>
    </div>
    <UAlert v-if="message" color="error" variant="subtle" role="alert" :description="message" />
    <UAlert
      v-if="review"
      color="info"
      variant="subtle"
      role="status"
      description="Die Änderung gilt für den gesamten E-Mail-Verkehr der Installation."
    />
    <div class="flex flex-wrap gap-2">
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        class="rounded-full"
        :loading="busy"
        :disabled="busy"
        >{{ review ? 'Änderung bestätigen' : 'Einstellungen prüfen' }}</UButton
      ><UButton
        type="button"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="!busy && (review ? (review = false) : emit('close'))"
        >Abbrechen</UButton
      >
    </div>
  </form>
</template>
