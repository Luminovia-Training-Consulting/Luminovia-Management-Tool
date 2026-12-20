<script setup lang="ts">
import { MailPlus, LoaderCircle } from 'lucide-vue-next'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import type { Person, SendResult } from '~/lib/people-directory'

defineProps<{
  person: Person
  inspect: boolean
  allowed: boolean
  busy: boolean
  blocked: boolean
  status?: SendResult
}>()
defineEmits<{ resend: [] }>()
const roles: Record<string, string> = {
  admin: 'Administration',
  owner: 'Inhaber',
  management: 'Management',
  lecturer: 'Dozent',
  senior_lecturer: 'Senior-Dozent',
  client: 'Unternehmen',
  participant: 'Teilnehmer',
  guest: 'Gast',
}
const booking = {
  setup: 'Konto noch offen',
  cv: 'Lebenslauf fehlt',
  contract: 'Gültiger Vertrag fehlt',
  ready: 'Buchbar',
}
const outcomes = {
  requested: 'Einrichtungslink angefordert. Bitte auch den Spamordner prüfen.',
  unavailable: 'Versand nicht bestätigt. Bitte prüfe den Status vor einem erneuten Versuch.',
  denied: 'Für dieses Konto ist kein erneuter Versand möglich.',
  changed: 'Die Kontodaten haben sich geändert. Bitte aktualisiere die Liste.',
}
</script>

<template>
  <article class="grid min-w-0 gap-4 p-5 lg:grid-cols-[minmax(12rem,1fr)_2fr] lg:items-start">
    <div class="min-w-0 space-y-1">
      <h3 class="font-semibold wrap-anywhere">{{ person.display_name || 'Ohne Anzeigenamen' }}</h3>
      <p class="text-xs text-muted-foreground">
        <code>{{ person.luminovia_user_id }}</code> {{ person.country }}
      </p>
      <p
        v-if="person.bio_de || person.bio_en"
        class="line-clamp-3 text-sm text-muted-foreground wrap-anywhere"
      >
        {{ person.bio_de?.trim() || person.bio_en }}
      </p>
    </div>
    <div v-if="person.account || (inspect && person.readiness)" class="grid gap-3">
      <div v-if="person.account" class="flex flex-wrap items-center gap-2">
        <Badge v-for="role in person.account.roles" :key="role" variant="outline">{{
          roles[role] ?? role
        }}</Badge>
        <Badge v-if="!person.account.active" variant="destructive">Gesperrt</Badge>
        <Badge v-else-if="allowed" variant="secondary">Einrichtung offen</Badge>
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
            <Badge :variant="person.readiness.setup ? 'success' : 'secondary'">{{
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
      <p
        v-if="status"
        role="status"
        class="text-sm"
        :class="status === 'requested' ? 'text-success' : 'text-danger'"
      >
        {{ outcomes[status] }}
      </p>
      <Button
        v-if="allowed && status !== 'requested' && status !== 'changed' && status !== 'denied'"
        variant="outline"
        type="button"
        class="justify-self-start"
        :disabled="blocked"
        @click="$emit('resend')"
      >
        <LoaderCircle v-if="busy" aria-hidden="true" class="animate-spin" />
        <MailPlus v-else aria-hidden="true" />
        Einrichtungslink erneut senden
      </Button>
    </div>
  </article>
</template>
