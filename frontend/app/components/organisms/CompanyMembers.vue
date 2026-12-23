<script setup lang="ts">
import { Mail, RefreshCw, ShieldCheck } from 'lucide-vue-next'
import { ref } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import {
  canCheckCompanySetup,
  type Company,
  type CompanyEmployee,
  type CompanySetup,
} from '~/lib/company-directory'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { AccountStatusMeta } from '~/lib/people-directory'

const props = defineProps<{
  actor: string
  company: Company
  rows: CompanyEmployee[]
  loading: boolean
  more: boolean
  busy: string
  states: Record<string, CompanySetup>
  memberMeta?: Record<string, AccountStatusMeta>
  memberMetaLoading?: boolean
  failure?: 'unavailable' | 'denied'
  canDelete?: boolean
  canUnlink?: boolean
}>()
const emit = defineEmits<{
  load: []
  'refresh-meta': []
  setup: [member: CompanyEmployee]
  remove: [member: CompanyEmployee]
  unlink: [member: CompanyEmployee]
}>()
const pendingUnlink = ref<CompanyEmployee>()
function confirmUnlink() {
  const member = pendingUnlink.value
  pendingUnlink.value = undefined
  if (member) emit('unlink', member)
}
const labels: Record<CompanySetup, string> = {
  eligible: 'Ersteinrichtung offen',
  restricted: 'Für dieses Konto ist kein Einrichtungslink verfügbar.',
  requested: 'Bestätigungsmail angefordert. Bitte auch den Spamordner prüfen.',
  denied: 'Keine Berechtigung für dieses Konto.',
  changed: 'Die Zuordnung hat sich geändert. Öffne das Unternehmen erneut.',
  unavailable: 'Anfrage fehlgeschlagen. Prüfe den Kontostatus erneut.',
}
function metaFor(id: string) {
  return props.memberMeta?.[id]
}
</script>

<template>
  <section class="space-y-3 border-t border-hairline pt-4" aria-label="Mitarbeitendenkonten">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-semibold">Mitarbeitendenkonten</h3>
      <Button
        v-if="rows.length"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="!!memberMetaLoading || loading"
        @click="$emit('refresh-meta')"
      >
        <RefreshCw class="size-3.5" :class="memberMetaLoading && 'animate-spin'" aria-hidden="true" />
        Kontostatus prüfen
      </Button>
    </div>
    <ul class="divide-y divide-hairline text-sm">
      <li v-for="member in rows" :key="member.id" class="space-y-2 py-3">
        <div class="flex flex-wrap items-center gap-2">
          <strong class="font-medium wrap-anywhere">{{ member.display_name || 'Firmenkonto' }}</strong>
          <Badge :variant="member.active ? 'success' : 'secondary'">{{
            member.active ? 'Aktiv' : 'Deaktiviert'
          }}</Badge>
          <Badge v-if="metaFor(member.id)?.email_confirmed_at" variant="success">
            E-Mail bestätigt · {{ formatDateTimeDe(metaFor(member.id)!.email_confirmed_at!) }}
          </Badge>
          <Badge v-else-if="metaFor(member.id)?.invite_status === 'failed'" variant="destructive">
            Mail-Zustellung fehlgeschlagen
          </Badge>
          <Badge v-else-if="metaFor(member.id)?.invite_status === 'sent'" variant="warning">
            Einladungsmail gesendet · Bestätigung offen
            <template v-if="metaFor(member.id)?.invite_sent_at">
              · {{ formatDateTimeDe(metaFor(member.id)!.invite_sent_at!) }}
            </template>
          </Badge>
        </div>
        <p v-if="metaFor(member.id)?.email" class="text-xs text-muted-foreground wrap-anywhere">
          {{ metaFor(member.id)!.email }}
        </p>
        <p
          v-if="metaFor(member.id) && metaFor(member.id)!.last_sign_in_at !== undefined"
          class="text-xs text-muted-foreground tabular-nums"
        >
          {{
            metaFor(member.id)!.last_sign_in_at
              ? 'Zuletzt aktiv ' + formatDateTimeDe(metaFor(member.id)!.last_sign_in_at!)
              : 'Noch nicht angemeldet'
          }}
        </p>
        <p v-if="states[member.id]" role="status" class="text-xs text-muted-foreground">
          {{ labels[states[member.id]!] }}
        </p>
        <Button
          v-if="
            canCheckCompanySetup(company, member, actor) &&
            (!states[member.id] || states[member.id] === 'eligible' || states[member.id] === 'unavailable')
          "
          variant="outline"
          class="w-full whitespace-normal"
          :disabled="!!busy || loading"
          @click="$emit('setup', member)"
        >
          <component :is="states[member.id] === 'eligible' ? Mail : ShieldCheck" aria-hidden="true" />
          {{
            busy === member.id
              ? 'Anfrage läuft …'
              : states[member.id] === 'eligible'
                ? 'Bestätigungsmail erneut senden'
                : 'Einrichtung prüfen'
          }}
          <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
        </Button>
        <div class="flex flex-wrap items-center gap-2">
          <Button variant="outline" size="sm" shape="pill" as-child>
            <NuxtLink :to="'/admin/accounts?user=' + member.id">Konto und Zuordnung verwalten</NuxtLink>
          </Button>
          <Button
            v-if="canUnlink && member.can_manage && member.id !== actor"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="!!busy || loading"
            @click="pendingUnlink = member"
          >
            Zuordnung aufheben
            <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
          </Button>
          <Button
            v-if="canDelete && member.can_manage"
            variant="ghost"
            size="sm"
            shape="pill"
            class="text-danger"
            :disabled="!!busy || loading"
            @click="$emit('remove', member)"
          >
            Konto löschen
            <span class="sr-only"> für {{ member.display_name || 'Firmenkonto' }}</span>
          </Button>
        </div>
      </li>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('load')" />
    <p v-else-if="!rows.length" class="text-sm text-muted-foreground">
      Keine Mitarbeitendenkonten verknüpft.
    </p>
    <InfiniteSentinel v-else-if="more && !busy" @visible="$emit('load')" />
    <Dialog
      :open="!!pendingUnlink"
      title="Zuordnung aufheben?"
      :description="`${pendingUnlink?.display_name || 'Firmenkonto'} wird von ${company.name} getrennt. Das Benutzerkonto selbst bleibt bestehen.`"
      @update:open="!$event && (pendingUnlink = undefined)"
    >
      <template #footer>
        <div class="flex justify-end gap-2">
          <Button variant="outline" @click="pendingUnlink = undefined">Abbrechen</Button>
          <Button variant="destructive" @click="confirmUnlink">Zuordnung aufheben</Button>
        </div>
      </template>
    </Dialog>
  </section>
</template>
