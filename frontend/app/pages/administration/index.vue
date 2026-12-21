<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useAcademyAuthority } from '~/composables/useAcademyAuthority'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { usePortal } from '~/composables/usePortal'
import {
  academyLabels,
  changeAccount,
  createAcademyEntry,
  creationError,
  type Creation,
  type AdminContext,
} from '~/lib/academy-admin'
import type { AcademyManagedAccount } from '~/lib/academy-schema'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AcademyCreate from '~/components/organisms/AcademyCreate.vue'
import AcademyGrants from '~/components/templates/AcademyGrants.vue'
import AcademyLicence from '~/components/templates/AcademyLicence.vue'
import AcademyBranding from '~/components/templates/AcademyBranding.vue'
const { directory, status, reload } = useAcademyAuthority()
const { capabilities } = useInstallation()
const { session } = usePortalAuth()
const client = usePortal()
const query = ref('')
const tab = ref<'accounts' | 'organisations'>('accounts')
const limit = ref(20)
const notice = ref('')
const error = ref('')
const busy = ref(false)
const modal = ref<
  | { kind: Creation['kind']; title: string }
  | { kind: 'management' | 'active' | 'roles'; title: string; row: AcademyManagedAccount }
>()
let controller: AbortController | undefined
watch(
  directory,
  (_, __, cleanup) => {
    controller = new AbortController()
    const current = controller
    cleanup(() => current.abort())
    busy.value = false
    modal.value = undefined
    error.value = ''
  },
  { immediate: true, flush: 'sync' },
)
onMounted(() => {
  if (directory.value) reload()
})
watch([tab, query], () => {
  limit.value = 20
})
watch(modal, () => {
  error.value = ''
})
const writable = computed(() => directory.value?.can_write && capabilities.value?.writable)
const matches = (name: string) =>
  name.toLocaleLowerCase('de').includes(query.value.trim().toLocaleLowerCase('de'))
const accounts = computed(
  () =>
    directory.value?.accounts.filter((row) => matches(row.display_name + ' ' + academyLabels[row.role])) ??
    [],
)
const organisations = computed(
  () => directory.value?.organisations.filter((row) => matches(row.name + ' ' + row.time_zone)) ?? [],
)
const count = computed(() => (tab.value === 'accounts' ? accounts.value.length : organisations.value.length))
function action(row: AcademyManagedAccount, kind: 'active' | 'management') {
  return kind === 'active'
    ? row.active
      ? 'Konto sperren'
      : 'Konto reaktivieren'
    : row.management_delegated
      ? 'Managementrechte entziehen'
      : 'Managementrechte vergeben'
}
function changed(message = 'Rollen aktualisiert.') {
  notice.value = message
  reload()
}
async function submit(entry?: Creation, key?: string) {
  const item = modal.value
  if (!item || !client || !session.value || !directory.value || !controller || busy.value || !writable.value)
    return
  const ctx: AdminContext = {
    client,
    session: session.value,
    directory: directory.value,
    flags: capabilities.value,
    signal: controller.signal,
  }
  busy.value = true
  error.value = notice.value = ''
  try {
    let message = 'Konto aktualisiert.'
    if (item.kind === 'active' || item.kind === 'management') await changeAccount(ctx, item.row.id, item.kind)
    else if (entry && key && entry.kind === item.kind) message = await createAcademyEntry(ctx, key, entry)
    else return
    if (!ctx.signal.aborted) changed(message)
  } catch (reason) {
    if (!ctx.signal.aborted)
      error.value = entry
        ? creationError(reason)
        : 'Änderung nicht bestätigt. Bitte erst den aktuellen Stand prüfen.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <AsyncState v-if="!directory" :state="capabilities?.academy ? status : 'denied'" @retry="reload" />
  <div v-else class="grid min-w-0 gap-5">
    <nav aria-label="Akademie verwalten" class="flex flex-wrap gap-2">
      <Button as-child variant="outline"
        ><NuxtLink to="/administration/audit">Verwaltungslog</NuxtLink></Button
      >
      <template v-if="directory.can_create_management">
        <Button as-child variant="outline"
          ><NuxtLink to="/administration/mail">E-Mail und Zustellung</NuxtLink></Button
        >
        <Button as-child variant="outline"><NuxtLink to="/support/access">Supportzugriff</NuxtLink></Button>
      </template>
    </nav>
    <AcademyLicence />
    <AcademyBranding v-if="directory.can_create_management&&writable&&session&&client" :client="client" :session="session"/>
    <p v-if="notice" role="status" class="text-sm">{{ notice }}</p>
    <p v-if="!writable" class="text-sm text-muted-foreground">
      Organisationen und Konten sind derzeit nur lesbar.
    </p>
    <Card class="grid min-w-0 gap-4">
      <div class="flex flex-wrap gap-2">
        <Button
          v-for="key in ['accounts', 'organisations'] as const"
          :key="key"
          :aria-pressed="tab === key"
          :variant="tab === key ? 'secondary' : 'ghost'"
          @click="tab = key"
          >{{ key === 'accounts' ? 'Akademiekonten' : 'Organisationen' }} ·
          {{ directory[key].length }}</Button
        >
      </div>
      <div class="flex flex-wrap items-end gap-3">
        <div class="min-w-0 grow"><SearchField v-model="query" label="Verzeichnis durchsuchen" /></div>
        <Button
          v-if="writable && tab === 'accounts'"
          @click="modal = { kind: 'account', title: 'Konto anlegen' }"
          >Konto anlegen</Button
        >
        <Button
          v-if="writable && tab === 'organisations'"
          @click="modal = { kind: 'organisation', title: 'Organisation anlegen' }"
          >Organisation anlegen</Button
        >
      </div>
      <p v-if="!count" class="text-sm text-muted-foreground">Keine passenden Einträge.</p>
      <ul v-else-if="tab === 'accounts'" class="divide-y text-sm">
        <li
          v-for="row in accounts.slice(0, limit)"
          :key="row.id"
          class="flex flex-wrap items-center justify-between gap-3 py-4"
        >
          <div class="min-w-0">
            <h2 class="break-words font-medium">{{ row.display_name }}</h2>
            <p class="mt-1 flex flex-wrap items-center gap-2 text-muted-foreground">
              {{ academyLabels[row.role] }}
              <Badge>{{
                !row.active ? 'Inaktiv' : row.confirmed ? 'Bestätigt' : 'Bestätigung ausstehend'
              }}</Badge>
            </p>
          </div>
          <div class="flex flex-wrap gap-2">
            <Button
              v-if="directory.can_create_management"
              size="sm"
              variant="outline"
              :aria-label="'Rollen · ' + row.display_name"
              @click="modal = { kind: 'roles', row, title: 'Rollen verwalten' }"
              >Rollen</Button
            >
            <template v-if="writable && row.id !== session?.user.id">
              <Button
                v-for="kind in (['active', 'management'] as const).filter((k) =>
                  k === 'active' ? row.can_set_active : row.can_set_management,
                )"
                :key="kind"
                size="sm"
                variant="outline"
                :aria-label="action(row, kind) + ' · ' + row.display_name"
                @click="modal = { kind, row, title: action(row, kind) }"
                >{{ action(row, kind) }}</Button
              >
            </template>
          </div>
        </li>
      </ul>
      <ul v-else class="divide-y text-sm">
        <li
          v-for="row in organisations.slice(0, limit)"
          :key="row.id"
          class="flex flex-wrap justify-between gap-2 py-4"
        >
          <span class="break-words font-medium">{{ row.name }}</span><span class="text-muted-foreground">{{
            row.time_zone
          }}</span>
        </li>
      </ul>
      <Button v-if="count > limit" variant="outline" @click="limit += 20">Weitere anzeigen</Button>
    </Card>
    <PanelDrawer
      v-if="modal"
      :open="true"
      :title="modal.title"
      :description="'row' in modal ? modal.row.display_name : 'Akademieverwaltung'"
      @update:open="!$event && !busy && (modal = undefined)"
    >
      <AcademyGrants
        v-if="modal.kind === 'roles'"
        :directory="directory"
        :id="modal.row.id"
        @changed="changed()"
      />
      <AcademyCreate
        v-else-if="modal.kind === 'account' || modal.kind === 'organisation'"
        :kind="modal.kind"
        :directory="directory"
        :busy="busy"
        @create="submit"
      />
      <div v-else class="grid gap-3">
        <p>Diese Änderung jetzt bestätigen?</p>
        <Button :disabled="busy || !!error" @click="submit()">{{ modal.title }}</Button>
      </div>
      <div v-if="error" role="alert" class="mt-4 grid gap-2 text-sm text-danger">
        {{ error }}<Button variant="outline" @click="reload">Stand aktualisieren</Button>
      </div>
    </PanelDrawer>
  </div>
</template>
