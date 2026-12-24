<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import AuthenticatorSetup from '~/components/molecules/AuthenticatorSetup.vue'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  configured: boolean
  ready: boolean
  busy: boolean
  connected: boolean
  error: string
  notice: string
  factors: readonly { id: string; label: string }[]
  linkType: 'invite' | 'pkce' | 'recovery' | 'invalid' | undefined
  passwordRequired: boolean
  enrollmentRequired: boolean
  enrollment: { secret: string; qr: string } | null
}>()
const emit = defineEmits<{
  signIn: [identifier: string, password: string]
  verify: [factor: string, code: string]
  password: [value: string]
  reset: [email: string]
  signOut: []
  enroll: []
  recheck: []
  accept: []
  dismiss: []
}>()
const recover = ref(false)
const email = ref('')
const password = ref('')
const visible = ref(false)
function toggleRecovery() {
  recover.value = !recover.value
  password.value = ''
  visible.value = false
}
const code = ref('')
const selected = ref('')
const challenge = computed(() => props.factors.length > 0)
const factorItems = computed<PortalSelectItem[]>(() =>
  props.factors.map((factor) => selectItem(factor.label, factor.id)),
)

function onFactorChange(value: unknown) {
  selected.value = fromSelectValue(value)
  code.value = ''
}

watch(
  () => props.factors,
  (list) => {
    code.value = ''
    selected.value = list[0]?.id ?? ''
  },
  { immediate: true },
)

const title = computed(() => {
  if (props.linkType === 'invalid') return 'Link prüfen'
  if (props.linkType === 'invite') return 'Einladung annehmen'
  if (props.linkType || props.passwordRequired) return 'Passwort festlegen'
  if (props.enrollmentRequired || props.enrollment) return 'Authenticator einrichten'
  if (challenge.value) return 'Anmeldung bestätigen'
  if (props.connected) return 'Portalzugriff'
  return recover.value ? 'Passwort zurücksetzen' : 'Anmelden'
})

function submit() {
  if (!props.ready || props.busy || !props.configured) return
  if (challenge.value) {
    emit('verify', selected.value, code.value)
    code.value = ''
  } else if (props.passwordRequired) {
    emit('password', password.value)
  } else if (!props.connected) {
    if (recover.value) emit('reset', email.value)
    else emit('signIn', email.value, password.value)
  }
  password.value = ''
  visible.value = false
}
</script>

<template>
  <UCard
    :class="[portalCardClass({ accent: 'blue' }), 'rounded-3xl shadow-md']"
    :ui="{ body: 'space-y-6 p-6 sm:p-8' }"
  >
    <header class="space-y-2">
      <h1 class="font-display text-2xl font-semibold tracking-tight">
        {{ title }}
      </h1>
      <p v-if="enrollmentRequired || enrollment" class="text-sm text-muted-foreground">
        Verbinde eine Authenticator-App, um dein Konto mit einem zweiten Faktor zu schützen.
      </p>
      <p v-else-if="challenge" class="text-sm text-muted-foreground">
        Gib den sechsstelligen Code aus deiner Authenticator-App ein.
      </p>
      <p v-else-if="!connected && configured && !linkType" class="text-sm text-muted-foreground">
        Verwende die E-Mail-Adresse deines Luminovia-Kontos.
      </p>
    </header>
    <UAlert v-if="notice && recover" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <p v-if="!ready" role="status" class="flex items-center gap-2 text-sm text-muted-foreground">
      <UIcon name="i-lucide-loader-circle" aria-hidden="true" class="size-4 animate-spin" /> Zugriff wird
      geprüft …
    </p>
    <div v-else-if="linkType && configured" class="grid gap-3">
      <UButton
        v-if="linkType !== 'invalid'"
        color="primary"
        variant="solid"
        class="justify-center rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
        :disabled="busy"
        @click="emit('accept')"
      >
        {{ linkType === 'invite' ? 'Einladung bestätigen' : 'Weiter zur Passworteingabe' }}
      </UButton>
      <UButton
        color="neutral"
        variant="ghost"
        class="justify-center rounded-full"
        :disabled="busy"
        @click="emit('dismiss')"
      >
        Zur Anmeldung
      </UButton>
    </div>
    <UButton
      v-else-if="enrollmentRequired"
      color="primary"
      variant="solid"
      class="w-full justify-center rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
      :disabled="busy"
      @click="emit('enroll')"
    >
      Authenticator verbinden
    </UButton>
    <form
      v-else-if="configured && (!connected || challenge || passwordRequired)"
      class="space-y-5"
      :aria-busy="busy"
      @submit.prevent="submit"
    >
      <template v-if="challenge">
        <AuthenticatorSetup v-if="enrollment" :enrollment="enrollment" />
        <div v-if="factors.length > 1" class="space-y-2">
          <label for="factor" class="text-sm font-medium">Gerät</label>
          <USelect
            id="factor"
            :model-value="toSelectValue(selected)"
            :items="factorItems"
            :disabled="busy"
            class="w-full"
            @update:model-value="onFactorChange"
          />
        </div>
        <div class="space-y-2">
          <label for="security-code" class="text-sm font-medium">Sicherheitscode</label>
          <UInput
            id="security-code"
            :model-value="code"
            autocomplete="one-time-code"
            inputmode="numeric"
            pattern="[0-9]{6}"
            maxlength="6"
            required
            :disabled="busy"
            class="w-full font-mono tracking-widest"
            @update:model-value="code = String($event ?? '')"
          />
        </div>
      </template>
      <div v-else-if="passwordRequired" class="space-y-2">
        <label for="new-password" class="text-sm font-medium">Neues Passwort</label>
        <UInput
          id="new-password"
          :model-value="password"
          type="password"
          autocomplete="new-password"
          required
          minlength="8"
          maxlength="128"
          aria-describedby="password-hint"
          :disabled="busy"
          class="w-full"
          @update:model-value="password = String($event ?? '')"
        />
        <p id="password-hint" class="text-sm text-muted-foreground">
          8 bis 128 Zeichen mit Groß- und Kleinbuchstaben, Zahl und Sonderzeichen.
        </p>
      </div>
      <template v-else>
        <div class="space-y-2">
          <label for="email" class="text-sm font-medium">E-Mail-Adresse</label>
          <UInput
            id="email"
            :model-value="email"
            name="email"
            type="email"
            autocomplete="username"
            autocapitalize="none"
            placeholder="name@beispiel.de"
            required
            maxlength="254"
            :disabled="busy"
            class="w-full"
            @update:model-value="email = String($event ?? '')"
          />
        </div>
        <div v-if="!recover" class="space-y-2">
          <label for="password" class="text-sm font-medium">Passwort</label>
          <div class="relative">
            <UInput
              id="password"
              :model-value="password"
              name="password"
              :type="visible ? 'text' : 'password'"
              autocomplete="current-password"
              required
              :disabled="busy"
              class="w-full pr-12"
              @update:model-value="password = String($event ?? '')"
            />
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="md"
              square
              :icon="visible ? 'i-lucide-eye-off' : 'i-lucide-eye'"
              class="absolute inset-y-0 right-0 text-muted-foreground"
              :aria-label="visible ? 'Passwort ausblenden' : 'Passwort anzeigen'"
              :disabled="busy"
              @click="visible = !visible"
            />
          </div>
        </div>
      </template>
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        :loading="busy"
        :icon="!busy && challenge ? 'i-lucide-shield-check' : undefined"
        :trailing-icon="!busy && !challenge ? 'i-lucide-arrow-right' : undefined"
        class="w-full justify-center rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
        :disabled="busy"
      >
        {{
          busy
            ? 'Bitte warten …'
            : challenge
              ? 'Code bestätigen'
              : passwordRequired
                ? 'Passwort speichern'
                : recover
                  ? 'Link anfordern'
                  : 'Anmelden'
        }}
      </UButton>
      <UButton
        v-if="!connected"
        type="button"
        class="w-full justify-center rounded-full"
        color="primary"
        variant="link"
        :disabled="busy"
        @click="toggleRecovery"
      >
        {{ recover ? 'Zur Anmeldung' : 'Passwort vergessen?' }}
      </UButton>
    </form>
    <div v-if="ready && connected" class="grid gap-2">
      <UButton
        v-if="!challenge"
        type="button"
        color="neutral"
        variant="outline"
        class="justify-center rounded-full"
        :disabled="busy"
        @click="emit('recheck')"
      >
        Zugriff erneut prüfen
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        class="justify-center rounded-full"
        :disabled="busy"
        @click="emit('signOut')"
      >
        Abmelden
      </UButton>
    </div>
  </UCard>
</template>
