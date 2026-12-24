<script setup lang="ts">
import { useRuntimeConfig } from '#imports'
import { ref, watch } from 'vue'
import PageTitle from '~/components/atoms/PageTitle.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { savePortalPassword, validPassword } from '~/lib/portal-setup'

const client = usePortal()
const { session, recheck } = usePortalAuth()
const { capabilities, state, refresh } = useInstallation()
const config = useRuntimeConfig().public
const password = ref('')
const repeat = ref('')
const busy = ref(false)
const message = ref('')
const done = ref(false)

function clear() {
  password.value = ''
  repeat.value = ''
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
    message.value = 'Bitte beachte die Passwortregeln.'
    return
  }
  if (password.value !== repeat.value) {
    message.value = 'Beide Eingaben müssen übereinstimmen.'
    return
  }
  busy.value = true
  message.value = ''
  const value = password.value
  clear()
  try {
    const assurance = await client.auth.mfa.getAuthenticatorAssuranceLevel()
    if (
      assurance.error ||
      !assurance.data.currentLevel ||
      (assurance.data.nextLevel === 'aal2' && assurance.data.currentLevel !== 'aal2')
    ) {
      await recheck()
      throw new Error('assurance')
    }
    if (session.value !== actor || !capabilities.value?.writable || !navigator.onLine) return
    await savePortalPassword(client, actor, config.supabaseUrl, config.supabasePublishableKey, value)
    if (session.value === actor) {
      done.value = true
      message.value = 'Dein Passwort wurde geändert.'
    }
  } catch {
    if (session.value === actor)
      message.value =
        'Die Änderung konnte nicht bestätigt werden. Prüfe deine Verbindung und melde dich erneut an.'
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <main class="grid min-h-dvh place-items-center bg-background px-4 py-8 text-foreground">
    <Card accent="blue" class="grid w-full max-w-md gap-5 rounded-3xl p-6 shadow-md">
      <PageTitle title="Passwort ändern" :level="1" size="xl" />
      <AsyncState v-if="state !== 'ready'" :state="state" @retry="refresh" />
      <p v-else-if="!capabilities?.writable">Änderungen sind momentan gesperrt.</p>
      <form v-else-if="session && !done" class="grid gap-4" @submit.prevent="change">
        <label class="grid gap-1">
          Neues Passwort
          <Input
            v-model="password"
            type="password"
            autocomplete="new-password"
            maxlength="128"
            required
            :disabled="busy"
            aria-describedby="rules"
          />
        </label>
        <p id="rules" class="text-sm text-muted-foreground">
          8 bis 128 Zeichen mit Groß- und Kleinbuchstaben, Ziffer und Sonderzeichen (z. B. !, # oder ?).
        </p>
        <label class="grid gap-1">
          Passwort wiederholen
          <Input
            v-model="repeat"
            type="password"
            autocomplete="new-password"
            maxlength="128"
            required
            :disabled="busy"
          />
        </label>
        <Button type="submit" variant="brand" shape="pill" :disabled="busy">Passwort speichern</Button>
      </form>
      <p v-if="message" role="status">{{ message }}</p>
      <Button as-child variant="outline" shape="pill"
        ><NuxtLink to="/settings">Zu den Einstellungen</NuxtLink></Button
      >
    </Card>
  </main>
</template>
