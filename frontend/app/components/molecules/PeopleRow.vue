<script setup lang="ts">
import { MailPlus, LoaderCircle } from 'lucide-vue-next'
import { ref } from 'vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { Person, SendResult } from '~/lib/people-directory'
import { roleNames as roles } from '~/lib/people-management'

defineProps<{
  person: Person
  inspect: boolean
  allowed: boolean
  busy: boolean
  blocked: boolean
  status?: SendResult
  details: boolean
  expanded: boolean
  activation: boolean
  activationError?: string
}>()
defineEmits<{ resend: []; toggle: []; activate: [] }>()
const confirm = ref(false)
const booking = {
  setup: 'Konto noch offen',
  cv: 'Lebenslauf fehlt',
  contract: 'Gültiger Vertrag fehlt',
  ready: 'Buchbar',
}
const outcomes = {
  requested: 'Bestätigungsmail angefordert. Bitte auch den Spamordner prüfen.',
  unavailable: 'Versand nicht bestätigt. Bitte prüfe den Status vor einem erneuten Versuch.',
  denied: 'Für dieses Konto ist kein erneuter Versand möglich.',
  changed: 'Die Kontodaten haben sich geändert. Bitte aktualisiere die Liste.',
}
</script>

<template>
  <article
    class="list-row-virtual grid min-w-0 gap-4 p-5 lg:grid-cols-[minmax(12rem,1fr)_2fr] lg:items-start"
    :class="person.account && !person.account.active && 'bg-danger/5'"
  >
    <div class="min-w-0 space-y-1">
      <h3 class="font-display font-semibold wrap-anywhere">
        {{ person.display_name || 'Ohne Anzeigenamen' }}
      </h3>
      <p v-if="person.account?.email" class="text-xs text-muted-foreground wrap-anywhere">
        {{ person.account.email }}
      </p>
      <p class="text-xs text-muted-foreground tabular-nums">
        <code>{{ person.luminovia_user_id }}</code> {{ person.country }}
      </p>
      <p
        v-if="person.account && person.account.last_sign_in_at !== undefined"
        class="text-xs text-muted-foreground tabular-nums"
      >
        {{
          person.account.last_sign_in_at
            ? 'Zuletzt aktiv ' + formatDateTimeDe(person.account.last_sign_in_at)
            : 'Noch nicht angemeldet'
        }}
      </p>
      <p
        v-if="person.bio_de || person.bio_en"
        class="line-clamp-3 text-sm text-muted-foreground wrap-anywhere"
      >
        {{ person.bio_de?.trim() || person.bio_en }}
      </p>
      <Button
        v-if="details"
        size="sm"
        shape="pill"
        variant="outline"
        :aria-expanded="expanded"
        @click="$emit('toggle')"
        >{{ expanded ? 'Schließen' : person.account ? 'Dokumente prüfen' : 'Profil ansehen' }}</Button
      >
    </div>
    <div v-if="person.account || (inspect && person.readiness)" class="grid gap-3">
      <div v-if="person.account" class="flex flex-wrap items-center gap-2">
        <Badge v-for="role in person.account.roles" :key="role" variant="outline">{{
          roles[role] ?? role
        }}</Badge>
        <Badge v-if="!person.account.active" variant="destructive">Gesperrt</Badge>
        <Badge v-else-if="allowed" variant="warning">Einrichtung offen</Badge>
        <Badge v-else variant="success">Aktiv</Badge>
        <Badge v-if="person.account.email_confirmed_at" variant="success">
          E-Mail bestätigt · {{ formatDateTimeDe(person.account.email_confirmed_at) }}
        </Badge>
        <Badge v-else-if="person.account.invite_status === 'failed'" variant="destructive">
          Mail-Zustellung fehlgeschlagen
        </Badge>
        <Badge v-else-if="person.account.invite_status === 'sent'" variant="warning">
          Einladungsmail gesendet · Bestätigung offen
          <template v-if="person.account.invite_sent_at">
            · {{ formatDateTimeDe(person.account.invite_sent_at) }}
          </template>
        </Badge>
      </div>
      <dl v-else-if="person.readiness" class="grid gap-3 sm:grid-cols-3">
        <div>
          <dt class="mb-1 text-xs text-muted-foreground">Einladung</dt>
          <dd class="text-sm">
            {{
              person.readiness.confirmed_after_invite === null
                ? 'Kein Nachweis'
                : person.readiness.confirmed_after_invite
                  ? 'E-Mail bestätigt'
                  : 'Bestätigung offen'
            }}
          </dd>
        </div>
        <div>
          <dt class="mb-1 text-xs text-muted-foreground">Konto</dt>
          <dd>
            <Badge :variant="person.readiness.setup ? 'success' : 'warning'">{{
              person.readiness.setup ? 'Eingerichtet' : 'Einrichtung offen'
            }}</Badge>
          </dd>
        </div>
        <div>
          <dt class="mb-1 text-xs text-muted-foreground">Buchung</dt>
          <dd>
            <Badge :variant="person.readiness.booking === 'ready' ? 'success' : 'outline'">{{
              booking[person.readiness.booking]
            }}</Badge>
          </dd>
        </div>
      </dl>
      <Alert v-if="status" :tone="status === 'requested' ? 'success' : 'destructive'" role="status">
        {{ outcomes[status] }}
      </Alert>
      <Alert v-if="activation && person.account && activationError" tone="destructive">
        {{ activationError }}
      </Alert>
      <div
        v-if="
          (!confirm && allowed && status !== 'requested' && status !== 'changed' && status !== 'denied') ||
          (activation && person.account && !activationError && !confirm)
        "
        class="flex flex-wrap items-center gap-2"
      >
        <Button
          v-if="!confirm && allowed && status !== 'requested' && status !== 'changed' && status !== 'denied'"
          variant="outline"
          size="sm"
          shape="pill"
          type="button"
          :disabled="blocked"
          @click="$emit('resend')"
        >
          <LoaderCircle v-if="busy" aria-hidden="true" class="animate-spin" />
          <MailPlus v-else aria-hidden="true" />
          {{ person.account ? 'Bestätigungsmail erneut senden' : 'Einrichtungslink erneut senden' }}
        </Button>
        <Button
          v-if="activation && person.account && !activationError && !confirm"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="blocked"
          @click="confirm = true"
          >{{ person.account.active ? 'Konto deaktivieren' : 'Konto aktivieren' }}</Button
        >
      </div>
      <div
        v-else-if="activation && person.account && !activationError && confirm"
        class="flex flex-wrap gap-2 text-sm"
      >
        <p class="w-full wrap-anywhere">
          {{ person.display_name }}
          {{
            person.account.active
              ? 'den Zugang zum Portal sperren?'
              : 'den Zugang zum Portal wieder erlauben?'
          }}
        </p>
        <Button
          size="sm"
          shape="pill"
          :variant="person.account.active ? 'destructive' : 'default'"
          :disabled="blocked"
          @click="$emit('activate')"
          >{{ person.account.active ? 'Deaktivieren' : 'Aktivieren' }}</Button
        >
        <Button size="sm" shape="pill" variant="outline" :disabled="blocked" @click="confirm = false"
          >Abbrechen</Button
        >
      </div>
    </div>
  </article>
</template>
