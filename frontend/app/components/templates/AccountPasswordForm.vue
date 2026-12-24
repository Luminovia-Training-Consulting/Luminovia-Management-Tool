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
    <UCard
      :class="[portalCardClass({ accent: 'blue' }), 'w-full max-w-md rounded-3xl shadow-md']"
      :ui="{ body: 'grid gap-5 p-6' }"
    >
      <PageTitle title="Passwort ändern" :level="1" size="xl" />
      <AsyncState v-if="state !== 'ready'" :state="state" @retry="refresh" />
      <p v-else-if="!capabilities?.writable">Änderungen sind momentan gesperrt.</p>
      <form v-else-if="session && !done" class="grid gap-4" @submit.prevent="change">
        <label class="grid gap-1">
          Neues Passwort
          <UInput
            :model-value="password"
            type="password"
            autocomplete="new-password"
            maxlength="128"
            required
            :disabled="busy"
            aria-describedby="rules"
            @update:model-value="password = String($event ?? '')"
          />
        </label>
        <p id="rules" class="text-sm text-muted-foreground">
          8 bis 128 Zeichen mit Groß- und Kleinbuchstaben, Ziffer und Sonderzeichen (z. B. !, # oder ?).
        </p>
        <label class="grid gap-1">
          Passwort wiederholen
          <UInput
            :model-value="repeat"
            type="password"
            autocomplete="new-password"
            maxlength="128"
            required
            :disabled="busy"
            @update:model-value="repeat = String($event ?? '')"
          />
        </label>
        <UButton
          type="submit"
          class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy"
          >Passwort speichern</UButton
        >
      </form>
      <p v-if="message" role="status">{{ message }}</p>
      <UButton to="/settings" color="neutral" variant="outline" class="rounded-full">
        Zu den Einstellungen
      </UButton>
    </UCard>
  </main>
</template>
