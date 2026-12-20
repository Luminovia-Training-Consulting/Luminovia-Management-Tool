<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ArrowRight, Eye, EyeOff, LoaderCircle, ShieldCheck } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'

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
  <Card class="space-y-6 p-6 sm:p-8">
    <header class="space-y-2">
      <h1 class="text-2xl font-semibold tracking-tight">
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
    <p v-if="notice && recover" role="status" class="text-sm text-success">{{ notice }}</p>
    <p v-if="error" role="alert" class="text-sm text-destructive">{{ error }}</p>
    <p v-if="!ready" role="status" class="flex items-center gap-2 text-sm text-muted-foreground">
      <LoaderCircle aria-hidden="true" class="size-4 animate-spin" /> Zugriff wird geprüft …
    </p>
    <div v-else-if="linkType && configured" class="grid gap-3">
      <Button v-if="linkType !== 'invalid'" :disabled="busy" @click="emit('accept')">
        {{ linkType === 'invite' ? 'Einladung bestätigen' : 'Weiter zur Passworteingabe' }}
      </Button>
      <Button variant="ghost" :disabled="busy" @click="emit('dismiss')">Zur Anmeldung</Button>
    </div>
    <Button v-else-if="enrollmentRequired" class="w-full" :disabled="busy" @click="emit('enroll')">
      Authenticator verbinden
    </Button>
    <form
      v-else-if="configured && (!connected || challenge || passwordRequired)"
      class="space-y-5"
      :aria-busy="busy"
      @submit.prevent="submit"
    >
      <template v-if="challenge">
        <div v-if="enrollment" class="grid gap-3 text-sm">
          <p>Scanne den QR-Code mit deiner App und gib den angezeigten Code ein.</p>
          <img
            v-if="enrollment.qr.startsWith('data:image/')"
            :src="enrollment.qr"
            alt="QR-Code zur Einrichtung"
            class="mx-auto size-48 rounded-md bg-primary-foreground p-2"
          />
          <details>
            <summary class="cursor-pointer">Schlüssel manuell eingeben</summary>
            <code class="break-all">{{ enrollment.secret }}</code>
          </details>
        </div>
        <div v-if="factors.length > 1" class="space-y-2">
          <label for="factor" class="text-sm font-medium">Gerät</label>
          <Select
            id="factor"
            v-model="selected"
            class="min-h-11 w-full rounded-md border border-input bg-card px-3"
            :disabled="busy"
            @change="code = ''"
          >
            <option v-for="factor in factors" :key="factor.id" :value="factor.id">{{ factor.label }}</option>
          </Select>
        </div>
        <div class="space-y-2">
          <label for="security-code" class="text-sm font-medium">Sicherheitscode</label>
          <Input
            id="security-code"
            v-model="code"
            autocomplete="one-time-code"
            inputmode="numeric"
            pattern="[0-9]{6}"
            maxlength="6"
            required
            :disabled="busy"
            class="font-mono tracking-widest"
          />
        </div>
      </template>
      <div v-else-if="passwordRequired" class="space-y-2">
        <label for="new-password" class="text-sm font-medium">Neues Passwort</label>
        <Input
          id="new-password"
          v-model="password"
          type="password"
          autocomplete="new-password"
          required
          minlength="8"
          maxlength="128"
          aria-describedby="password-hint"
          :disabled="busy"
        />
        <p id="password-hint" class="text-sm text-muted-foreground">
          8 bis 128 Zeichen mit Groß- und Kleinbuchstaben, Zahl und Sonderzeichen.
        </p>
      </div>
      <template v-else>
        <div class="space-y-2">
          <label for="email" class="text-sm font-medium">E-Mail-Adresse</label>
          <Input
            id="email"
            v-model="email"
            name="email"
            type="email"
            autocomplete="username"
            autocapitalize="none"
            placeholder="name@beispiel.de"
            required
            maxlength="254"
            :disabled="busy"
          />
        </div>
        <div v-if="!recover" class="space-y-2">
          <label for="password" class="text-sm font-medium">Passwort</label>
          <div class="relative">
            <Input
              id="password"
              v-model="password"
              name="password"
              :type="visible ? 'text' : 'password'"
              autocomplete="current-password"
              required
              :disabled="busy"
              class="pr-12"
            />
            <Button
              type="button"
              variant="ghost"
              size="icon"
              class="absolute inset-y-0 right-0 text-muted-foreground"
              :aria-label="visible ? 'Passwort ausblenden' : 'Passwort anzeigen'"
              :disabled="busy"
              @click="visible = !visible"
            >
              <EyeOff v-if="visible" aria-hidden="true" />
              <Eye v-else aria-hidden="true" />
            </Button>
          </div>
        </div>
      </template>
      <Button type="submit" class="w-full" :disabled="busy">
        <LoaderCircle v-if="busy" class="animate-spin" aria-hidden="true" />
        <ShieldCheck v-else-if="challenge" aria-hidden="true" />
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
        <ArrowRight v-if="!busy && !challenge" aria-hidden="true" />
      </Button>
      <Button
        v-if="!connected"
        type="button"
        class="w-full"
        variant="link"
        :disabled="busy"
        @click="toggleRecovery"
      >
        {{ recover ? 'Zur Anmeldung' : 'Passwort vergessen?' }}
      </Button>
    </form>
    <div v-if="ready && connected" class="grid gap-2">
      <Button v-if="!challenge" type="button" variant="outline" :disabled="busy" @click="emit('recheck')"
        >Zugriff erneut prüfen</Button
      >
      <Button type="button" variant="ghost" :disabled="busy" @click="emit('signOut')">Abmelden</Button>
    </div>
  </Card>
</template>
