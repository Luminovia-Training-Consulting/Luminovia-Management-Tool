<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref, watch } from 'vue'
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
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Dialog from '~/components/ui/Dialog.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AdminOverviewNav from '~/components/molecules/AdminOverviewNav.vue'
import AdminOverviewDirectory from '~/components/organisms/AdminOverviewDirectory.vue'
import AcademyLicence from '~/components/templates/AcademyLicence.vue'

const AcademyCreate = defineAsyncComponent(() => import('~/components/organisms/AcademyCreate.vue'))
const AcademyGrants = defineAsyncComponent(() => import('~/components/templates/AcademyGrants.vue'))
const AcademyBranding = defineAsyncComponent(() => import('~/components/templates/AcademyBranding.vue'))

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
let modalOwnerId = ''
watch(
  [directory, () => session.value?.user.id],
  ([nextDir, userId], _, cleanup) => {
    controller = new AbortController()
    const current = controller
    cleanup(() => current.abort())
    busy.value = false
    if (modalOwnerId && modalOwnerId !== (userId ?? '')) {
      modal.value = undefined
      error.value = ''
    } else if (modal.value && 'row' in modal.value && nextDir) {
      const targetId = modal.value.row.id
      const refreshed = nextDir.accounts.find((entry) => entry.id === targetId)
      if (refreshed) {
        modal.value = { ...modal.value, row: refreshed }
      }
    }
    modalOwnerId = userId ?? ''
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
const writable = computed(() => Boolean(directory.value?.can_write && capabilities.value?.writable))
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
    if (!ctx.signal.aborted) {
      modal.value = undefined
      changed(message)
    }
  } catch (reason) {
    if (!ctx.signal.aborted)
      error.value = entry
        ? creationError(reason)
        : 'Änderung nicht bestätigt. Bitte erst den aktuellen Stand prüfen.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
async function bulkSetActive(ids: string[], targetActive: boolean) {
  if (!client || !session.value || !directory.value || !controller || busy.value || !writable.value) return
  const ctx: AdminContext = {
    client,
    session: session.value,
    directory: directory.value,
    flags: capabilities.value,
    signal: controller.signal,
  }
  const idSet = new Set(ids)
  const targets = directory.value.accounts.filter(
    (row) =>
      idSet.has(row.id) &&
      row.id !== session.value?.user.id &&
      row.can_set_active &&
      row.active !== targetActive,
  )
  if (!targets.length) {
    error.value = targetActive
      ? 'Keine auswählbaren inaktiven Konten markiert.'
      : 'Keine auswählbaren aktiven Konten markiert.'
    return
  }
  busy.value = true
  notice.value = ''
  error.value = ''
  let ok = 0
  let failedCount = 0
  try {
    for (const row of targets) {
      if (ctx.signal.aborted) return
      try {
        await changeAccount(ctx, row.id, 'active')
        ok++
      } catch {
        failedCount++
      }
    }
    if (ctx.signal.aborted) return
    if (ok) {
      notice.value = targetActive ? `${ok} Konto/Konten aktiviert.` : `${ok} Konto/Konten gesperrt.`
    }
    if (failedCount) {
      error.value = `${failedCount} Änderung(en) konnten nicht bestätigt werden.`
    }
    reload()
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <AsyncState v-if="!directory" :state="capabilities?.academy ? status : 'denied'" @retry="reload" />
  <div v-else class="grid min-w-0 gap-5">
    <PageHeader
      :level="2"
      accent="mint"
      title="Akademieverwaltung"
      description="Lizenz, Erscheinungsbild, Konten und Organisationen verwalten."
    />
    <AdminOverviewNav :can-create-management="directory.can_create_management" />
    <AcademyLicence />
    <AcademyBranding
      v-if="directory.can_create_management && writable && session && client"
      :client="client"
      :session="session"
    />
    <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    <Alert v-if="error && !modal" tone="destructive">{{ error }}</Alert>
    <Alert v-if="!writable" tone="info"> Organisationen und Konten sind derzeit nur lesbar. </Alert>
    <AdminOverviewDirectory
      v-model:tab="tab"
      v-model:query="query"
      :limit="limit"
      :writable="writable"
      :busy="busy"
      :can-create-management="directory.can_create_management"
      :current-user-id="session?.user.id"
      :accounts="accounts"
      :organisations="organisations"
      :total-accounts="directory.accounts.length"
      :total-organisations="directory.organisations.length"
      @load-more="limit += 20"
      @open-create="
        modal = { kind: $event, title: $event === 'account' ? 'Konto anlegen' : 'Organisation anlegen' }
      "
      @open-account="modal = $event"
      @bulk-set-active="bulkSetActive"
    />
    <Dialog
      v-if="modal"
      :open="true"
      :title="modal.title"
      :description="'row' in modal ? modal.row.display_name : 'Akademieverwaltung'"
      class="max-h-[92dvh] w-[min(44rem,calc(100%-2rem))]"
      @update:open="!$event && !busy && (modal = undefined)"
    >
      <AcademyGrants
        v-if="modal.kind === 'roles'"
        :id="modal.row.id"
        :directory="directory"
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
        <Button shape="pill" :disabled="busy || !!error" @click="submit()">{{ modal.title }}</Button>
      </div>
      <Alert v-if="error" tone="destructive" class="mt-4 grid gap-2">
        <span>{{ error }}</span>
        <Button variant="outline" shape="pill" class="justify-self-start" @click="reload"
          >Stand aktualisieren</Button
        >
      </Alert>
    </Dialog>
  </div>
</template>
