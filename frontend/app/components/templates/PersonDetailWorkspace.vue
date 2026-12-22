<script setup lang="ts">
import { useRoute, navigateTo } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { ArrowLeft, FileSignature, MessageSquare, MoreHorizontal, Trash2, UserCog } from 'lucide-vue-next'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import TakeoverExemption from '~/components/templates/TakeoverExemption.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { deletionAccess } from '~/lib/entity-removal'
import type { Person } from '~/lib/people-directory'
import type { PeopleContext, PersonDetails } from '~/lib/people-details'
import { readProfileRoles } from '~/lib/profile'
import { canManageTakeover } from '~/lib/takeover'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const route = useRoute()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const ctx = shallowRef<PeopleContext>()
const user = shallowRef<string>()
const person = shallowRef<Person>()
const loadedName = ref('')
const canDeleteAccount = ref(false)
const deleteDialogOpen = ref(false)
const isSelf = computed(() => Boolean(user.value && user.value === session.value?.user.id))

const manageItems = computed<MenuActionItem[]>(() => {
  if (!permissions.value.includes('users.manage') || !user.value) return []
  const items: MenuActionItem[] = []
  if (permissions.value.includes('contracts.manage')) {
    items.push({ key: 'contracts', label: 'Verträge verwalten', icon: FileSignature })
  }
  items.push({ key: 'account', label: 'Konto & Rollen verwalten', icon: UserCog })
  if (canDeleteAccount.value && !isSelf.value) {
    items.push({
      key: 'delete',
      label: 'Account endgültig löschen',
      icon: Trash2,
      destructive: true,
      separatorBefore: true,
    })
  }
  return items
})

watch(
  [session, permissions, () => route.fullPath],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    ctx.value = undefined
    person.value = undefined
    loadedName.value = ''
    canDeleteAccount.value = false
    deleteDialogOpen.value = false
    user.value = z.uuid().safeParse(route.params.id).data
    if (!session.value || !client || !user.value) return
    if (
      route.query.expertise === '1' &&
      permissions.value.includes('users.manage') &&
      permissions.value.includes('qualifications.verify')
    ) {
      void navigateTo({ path: '/admin/accounts', query: { user: user.value } }, { replace: true })
      return
    }
    const nextCtx: PeopleContext = {
      client,
      session: session.value,
      permissions: permissions.value,
      roles: [],
      signal: controller.signal,
    }
    ctx.value = nextCtx
    person.value = {
      id: user.value,
      display_name: 'Profil',
      bio_de: null,
      bio_en: null,
      country: '',
      luminovia_user_id: null,
    }
    if (permissions.value.includes('users.manage')) {
      void readProfileRoles(client, session.value, controller.signal)
        .then((roles) => {
          if (controller.signal.aborted || ctx.value !== nextCtx) return
          const updatedCtx: PeopleContext = { ...nextCtx, roles }
          ctx.value = updatedCtx
          if (roles.some((role) => role === 'admin' || role === 'owner')) {
            void deletionAccess(updatedCtx)
              .then((info) => {
                if (!controller.signal.aborted && ctx.value === updatedCtx) {
                  canDeleteAccount.value = info.kinds.includes('account')
                }
              })
              .catch(() => {
                if (!controller.signal.aborted && ctx.value === updatedCtx) {
                  canDeleteAccount.value = false
                }
              })
          }
        })
        .catch(() => {
          // Optional role lookup gates admin-only controls without blocking profile evidence.
        })
    }
  },
  { immediate: true, flush: 'sync' },
)

function onLoaded(details: PersonDetails) {
  if (details.display_name) loadedName.value = details.display_name
}

function onManageSelect(key: string) {
  if (!user.value) return
  switch (key) {
    case 'contracts':
      void navigateTo({ path: '/admin/contracts', query: { user: user.value } })
      return
    case 'account':
      void navigateTo({ path: '/admin/accounts', query: { user: user.value } })
      return
    case 'delete':
      deleteDialogOpen.value = true
      return
  }
}

function onAccountDeleted() {
  deleteDialogOpen.value = false
  void navigateTo('/admin/accounts')
}
</script>
<template>
  <div v-if="ctx && user && person" class="mx-auto grid min-w-0 max-w-5xl gap-4">
    <PageHeader :title="loadedName || 'Profil'" eyebrow="Personen" accent="mint" :level="2">
      <template #actions>
        <Button as-child variant="outline" size="sm" shape="pill">
          <NuxtLink to="/people">
            <ArrowLeft class="size-4" aria-hidden="true" />
            Zurück zu Personen
          </NuxtLink>
        </Button>
        <Button v-if="!isSelf" as-child variant="brand" size="sm" shape="pill">
          <NuxtLink :to="{ path: '/chat', query: { contact: user } }">
            <MessageSquare class="size-4" aria-hidden="true" />
            Nachricht senden
          </NuxtLink>
        </Button>
        <DropdownMenu v-if="manageItems.length" :items="manageItems" @select="onManageSelect">
          <template #trigger>
            <Button variant="outline" size="sm" shape="pill" aria-label="Verwalten">
              <MoreHorizontal class="size-4" aria-hidden="true" />
              Verwalten
            </Button>
          </template>
        </DropdownMenu>
      </template>
    </PageHeader>
    <TakeoverExemption
      v-if="canManageTakeover(ctx.roles, ctx.permissions, 'lecturer') && !isSelf"
      :ctx="ctx"
      kind="lecturer"
      :id="user"
      silent-denied
    />
    <Card accent="mint" class="overflow-hidden rounded-2xl p-0">
      <PeopleEvidence :ctx="ctx" :person="person" hide-heading @loaded="onLoaded" />
    </Card>
    <PermanentDeletionDialog
      v-if="deleteDialogOpen"
      :open="deleteDialogOpen"
      :ctx="ctx"
      kind="account"
      :target-id="user"
      :target-label="loadedName || user"
      @update:open="deleteDialogOpen = $event"
      @deleted="onAccountDeleted"
    />
  </div>
  <AsyncState v-else state="denied" />
</template>
