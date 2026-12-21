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
} from '~/lib/admin-mail'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ ctx: AdminContext; config: MailConfig }>()
const protocols = availableProtocols(props.ctx)
const emit = defineEmits<{ close: []; saved: [] }>()
const draft = ref<MailDraft>({
  smtp: transportDraft(props.config, 'smtp'),
  imap: transportDraft(props.config, 'imap'),
})
const review = ref(false)
const busy = ref(false)
const message = ref('')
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
  try {
    await saveMail(props.ctx, props.config, draft.value)
    if (!props.ctx.signal.aborted) emit('saved')
  } catch {
    message.value = 'Speichern nicht bestätigt. Bitte Einstellungen und aktuellen Versionsstand prüfen.'
  } finally {
    for (const name of protocols) draft.value[name].password = draft.value[name].username = ''
    busy.value = review.value = false
  }
}
</script>
<template>
  <form class="grid min-w-0 gap-4" autocomplete="off" @submit.prevent="save">
    <div class="grid min-w-0 gap-3 lg:grid-cols-2">
      <Card v-for="name in protocols" :key="name" class="grid min-w-0 content-start gap-3 p-4 text-sm">
        <strong>{{ name.toUpperCase() }}</strong>
        <p v-if="review" class="wrap-anywhere">
          {{
            draft[name].enabled
              ? draft[name].host + ' · ' + draft[name].port + ' · ' + draft[name].security
              : 'Deaktiviert'
          }}
          {{ draft[name].password ? '· Zugangsdaten ersetzen' : '' }}
        </p>
        <template v-else>
          <Button
            variant="outline"
            :aria-pressed="draft[name].enabled"
            @click="draft[name].enabled = !draft[name].enabled"
            >{{ draft[name].enabled ? 'Aktiv' : 'Inaktiv' }}</Button
          >
          <template v-if="draft[name].enabled">
            <label>Server<Input v-model="draft[name].host" required maxlength="253" /></label>
            <label
              >Verschlüsselung<Select v-model="draft[name].security"
                ><option value="implicit_tls">TLS</option>
                <option value="starttls">STARTTLS</option></Select
              ></label
            >
            <label
              >Port<Input v-model="draft[name].port" inputmode="numeric" pattern="[0-9]{1,5}" required
            /></label>
            <template v-if="name === 'smtp'">
              <label>Absendername<Input v-model="draft.smtp.sender_name" maxlength="120" required /></label>
              <label>Absenderadresse<Input v-model="draft.smtp.sender_email" type="email" required /></label>
            </template>
            <p v-if="config[name].credentials_configured">
              Beide Felder leer lassen, um die Zugangsdaten beizubehalten.
            </p>
            <label
              >Benutzername<Input v-model="draft[name].username" autocomplete="off" maxlength="254"
            /></label>
            <label
              >Passwort<Input
                v-model="draft[name].password"
                autocomplete="new-password"
                type="password"
                maxlength="1024"
            /></label>
          </template>
        </template>
      </Card>
    </div>
    <p v-if="message" role="alert" class="text-danger">{{ message }}</p>
    <p v-if="review">Die Änderung gilt für den gesamten E-Mail-Verkehr der Installation.</p>
    <div class="flex flex-wrap gap-2">
      <Button type="submit" :disabled="busy">{{
        review ? 'Änderung bestätigen' : 'Einstellungen prüfen'
      }}</Button><Button variant="outline" :disabled="busy" @click="review ? (review = false) : emit('close')"
        >Abbrechen</Button
      >
    </div>
  </form>
</template>
