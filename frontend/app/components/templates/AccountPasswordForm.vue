<script setup lang="ts">
import { useRuntimeConfig } from '#imports'
import { ref, watch } from 'vue'
import PageTitle from '~/components/atoms/PageTitle.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { savePortalPassword, validPassword } from '~/lib/portal-setup'
import { portalCardClass } from '~/lib/tones'

const client = usePortal()
const { session, recheck } = usePortalAuth()
const { capabilities, state, refresh } = useInstallation()
const config = useRuntimeConfig().public
const password = ref('')
const repeat = ref('')
const showPassword = ref(false)
const showRepeat = ref(false)
const busy = ref(false)
const message = ref('')
const messageTone = ref<'success' | 'error'>('success')
const done = ref(false)

function clear() {
  password.value = ''
  repeat.value = ''
  showPassword.value = false
  showRepeat.value = false
}

watch(
  () => session.value?.user.id,
  () => {
    clear()
    message.value = ''
    done.value = false
  },
)

async function change() {
  const actor = session.value
  if (!client || !actor || !capabilities.value?.writable || busy.value || done.value) return
  if (!validPassword(password.value)) {
    messageTone.value = 'error'
    message.value = 'Bitte beachte die Passwortregeln.'
    return
  }
  if (password.value !== repeat.value) {
    messageTone.value = 'error'
    message.value = 'Beide Eingaben müssen übereinstimmen.'
    return
  }
  const isOffline = () => typeof navigator !== 'undefined' && !navigator.onLine
  if (isOffline()) {
    messageTone.value = 'error'
    message.value = 'Keine Internetverbindung. Bitte verbinde dich erneut und versuche es noch einmal.'
    return
  }
  const actorId = actor.user.id
  busy.value = true
  message.value = ''
  const value = password.value
  try {
    const assurance = await client.auth.mfa.getAuthenticatorAssuranceLevel()
    if (isOffline()) {
      if (session.value?.user.id === actorId) {
        messageTone.value = 'error'
        message.value = 'Keine Internetverbindung. Bitte verbinde dich erneut und versuche es noch einmal.'
      }
      return
    }
    if (assurance.error || !assurance.data?.currentLevel) {
      throw new Error('assurance')
    }
    if (assurance.data.nextLevel === 'aal2' && assurance.data.currentLevel !== 'aal2') {
      await recheck()
      throw new Error('assurance')
    }
    if (isOffline()) {
      if (session.value?.user.id === actorId) {
        messageTone.value = 'error'
        message.value = 'Keine Internetverbindung. Bitte verbinde dich erneut und versuche es noch einmal.'
      }
      return
    }
    if (session.value?.user.id !== actorId) return
    if (!capabilities.value?.writable) {
      messageTone.value = 'error'
      message.value = 'Änderungen sind momentan gesperrt.'
      return
    }
    await savePortalPassword(client, session.value, config.supabaseUrl, config.supabasePublishableKey, value)
    if (session.value?.user.id === actorId) {
      clear()
      done.value = true
      messageTone.value = 'success'
      message.value = 'Dein Passwort wurde geändert.'
    }
  } catch {
    if (session.value?.user.id === actorId) {
      messageTone.value = 'error'
      message.value = isOffline()
        ? 'Keine Internetverbindung. Bitte verbinde dich erneut und versuche es noch einmal.'
        : 'Die Änderung konnte nicht bestätigt werden. Prüfe deine Verbindung und versuche es erneut.'
    }
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div
    :class="
      session
        ? 'grid min-h-[calc(100dvh-10rem)] place-items-center px-4 py-8 text-default'
        : 'grid min-h-dvh place-items-center bg-canvas px-4 py-8 text-default'
    "
  >
    <UCard
      :class="[portalCardClass({ accent: 'blue' }), 'w-full max-w-md rounded-3xl shadow-md']"
      :ui="{ body: 'grid gap-5 p-6' }"
    >
      <PageTitle title="Passwort ändern" :level="session ? 2 : 1" size="xl" />
      <AsyncState v-if="state !== 'ready'" :state="state" @retry="refresh" />
      <p v-else-if="!capabilities?.writable">Änderungen sind momentan gesperrt.</p>
      <form v-else-if="session && !done" class="grid gap-4" @submit.prevent="change">
        <div class="grid gap-1">
          <label for="account-new-password" class="text-sm font-medium">Neues Passwort</label>
          <div class="relative">
            <UInput
              id="account-new-password"
              :model-value="password"
              :type="showPassword ? 'text' : 'password'"
              autocomplete="new-password"
              maxlength="128"
              required
              :disabled="busy"
              aria-describedby="rules"
              class="w-full pr-12"
              @update:model-value="password = String($event ?? '')"
            />
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="md"
              square
              :icon="showPassword ? 'i-lucide-eye-off' : 'i-lucide-eye'"
              class="absolute inset-y-0 right-0 text-muted"
              :aria-label="showPassword ? 'Passwort ausblenden' : 'Passwort anzeigen'"
              :disabled="busy"
              @click="showPassword = !showPassword"
            />
          </div>
        </div>
        <p id="rules" class="text-sm text-muted">
          8 bis 128 Zeichen mit Groß- und Kleinbuchstaben, Ziffer und Sonderzeichen (z. B. !, # oder ?).
        </p>
        <div class="grid gap-1">
          <label for="account-repeat-password" class="text-sm font-medium">Passwort wiederholen</label>
          <div class="relative">
            <UInput
              id="account-repeat-password"
              :model-value="repeat"
              :type="showRepeat ? 'text' : 'password'"
              autocomplete="new-password"
              maxlength="128"
              required
              :disabled="busy"
              class="w-full pr-12"
              @update:model-value="repeat = String($event ?? '')"
            />
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="md"
              square
              :icon="showRepeat ? 'i-lucide-eye-off' : 'i-lucide-eye'"
              class="absolute inset-y-0 right-0 text-muted"
              :aria-label="showRepeat ? 'Wiederholung ausblenden' : 'Wiederholung anzeigen'"
              :disabled="busy"
              @click="showRepeat = !showRepeat"
            />
          </div>
        </div>
        <UButton
          type="submit"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy"
          >Passwort speichern</UButton
        >
      </form>
      <UAlert
        v-if="message"
        :color="messageTone"
        variant="subtle"
        :role="messageTone === 'error' ? 'alert' : 'status'"
        :description="message"
      />
      <UButton to="/settings" color="neutral" variant="outline" class="rounded-full">
        Zu den Einstellungen
      </UButton>
    </UCard>
  </div>
</template>
