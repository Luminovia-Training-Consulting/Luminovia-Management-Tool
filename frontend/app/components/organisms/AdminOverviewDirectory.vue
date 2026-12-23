<script setup lang="ts">
import { academyLabels } from '~/lib/academy-admin'
import type { AcademyAdministration, AcademyManagedAccount } from '~/lib/academy-schema'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { Building2, Plus, UsersRound } from 'lucide-vue-next'

const props = defineProps<{
  tab: 'accounts' | 'organisations'
  query: string
  limit: number
  writable: boolean
  canCreateManagement: boolean
  currentUserId?: string
  accounts: AcademyManagedAccount[]
  organisations: AcademyAdministration['organisations']
  totalAccounts: number
  totalOrganisations: number
}>()

const emit = defineEmits<{
  'update:tab': [value: 'accounts' | 'organisations']
  'update:query': [value: string]
  loadMore: []
  openCreate: [kind: 'account' | 'organisation']
  openAccount: [
    payload: { kind: 'management' | 'active' | 'roles'; title: string; row: AcademyManagedAccount },
  ]
}>()

const counts = (key: 'accounts' | 'organisations') =>
  key === 'accounts' ? props.totalAccounts : props.totalOrganisations
const visibleCount = () => (props.tab === 'accounts' ? props.accounts.length : props.organisations.length)

function actionLabel(row: AcademyManagedAccount, kind: 'active' | 'management') {
  return kind === 'active'
    ? row.active
      ? 'Konto sperren'
      : 'Konto reaktivieren'
    : row.management_delegated
      ? 'Managementrechte entziehen'
      : 'Managementrechte vergeben'
}
</script>
<template>
  <Card accent="mint" class="grid min-w-0 gap-4 rounded-2xl">
    <div
      class="flex w-fit max-w-full flex-wrap gap-1.5 rounded-2xl border border-hairline/80 bg-surface-muted/50 p-1.5"
    >
      <Button
        v-for="key in ['accounts', 'organisations'] as const"
        :key="key"
        shape="pill"
        :aria-pressed="tab === key"
        :variant="tab === key ? 'tinted' : 'ghost'"
        @click="emit('update:tab', key)"
        ><UsersRound v-if="key === 'accounts'" aria-hidden="true" /><Building2 v-else aria-hidden="true" />{{
          key === 'accounts' ? 'Akademiekonten' : 'Organisationen'
        }}
        · {{ counts(key) }}</Button
      >
    </div>
    <div class="flex flex-wrap items-end gap-3">
      <div class="min-w-0 grow">
        <SearchField
          :model-value="query"
          label="Verzeichnis durchsuchen"
          @update:model-value="emit('update:query', $event ?? '')"
        />
      </div>
      <Button v-if="writable && tab === 'accounts'" shape="pill" @click="emit('openCreate', 'account')"
        ><Plus aria-hidden="true" />Konto anlegen</Button
      >
      <Button
        v-if="writable && tab === 'organisations'"
        shape="pill"
        @click="emit('openCreate', 'organisation')"
        ><Plus aria-hidden="true" />Organisation anlegen</Button
      >
    </div>
    <p v-if="!visibleCount()" class="text-sm text-muted-foreground">Keine passenden Einträge.</p>
    <ul v-else-if="tab === 'accounts'" class="divide-y divide-hairline/80 text-sm">
      <li
        v-for="row in accounts.slice(0, limit)"
        :key="row.id"
        class="list-row-virtual flex flex-wrap items-center justify-between gap-3 py-4"
      >
        <div class="min-w-0">
          <h3 class="font-medium wrap-anywhere">{{ row.display_name }}</h3>
          <p class="mt-1 flex flex-wrap items-center gap-2 text-muted-foreground">
            {{ academyLabels[row.role] }}
            <Badge :variant="!row.active ? 'danger' : row.confirmed ? 'success' : 'warning'">{{
              !row.active ? 'Inaktiv' : row.confirmed ? 'Bestätigt' : 'Bestätigung ausstehend'
            }}</Badge>
          </p>
        </div>
        <div class="flex flex-wrap gap-2">
          <Button
            v-if="canCreateManagement"
            size="sm"
            variant="outline"
            shape="pill"
            :aria-label="'Rollen · ' + row.display_name"
            @click="emit('openAccount', { kind: 'roles', row, title: 'Rollen verwalten' })"
            >Rollen</Button
          >
          <template v-if="writable && row.id !== currentUserId">
            <Button
              v-for="kind in (['active', 'management'] as const).filter((k) =>
                k === 'active' ? row.can_set_active : row.can_set_management,
              )"
              :key="kind"
              size="sm"
              variant="outline"
              shape="pill"
              :aria-label="actionLabel(row, kind) + ' · ' + row.display_name"
              @click="emit('openAccount', { kind, row, title: actionLabel(row, kind) })"
              >{{ actionLabel(row, kind) }}</Button
            >
          </template>
        </div>
      </li>
    </ul>
    <ul v-else class="divide-y divide-hairline/80 text-sm">
      <li
        v-for="row in organisations.slice(0, limit)"
        :key="row.id"
        class="list-row-virtual flex flex-wrap justify-between gap-2 py-4"
      >
        <span class="font-medium wrap-anywhere">{{ row.name }}</span><span class="text-muted-foreground">{{
          row.time_zone
        }}</span>
      </li>
    </ul>
    <template v-if="visibleCount() > limit">
      <p class="text-xs text-muted-foreground tabular-nums">
        {{ Math.min(limit, visibleCount()) }} von {{ visibleCount() }} angezeigt
      </p>
      <InfiniteSentinel :key="tab + ':' + limit" @visible="emit('loadMore')" />
    </template>
  </Card>
</template>
