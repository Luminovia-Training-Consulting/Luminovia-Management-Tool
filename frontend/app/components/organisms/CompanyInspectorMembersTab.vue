<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import type { Company, CompanyEmployee, CompanySetup } from '~/lib/company-directory'
import type { AccountStatusMeta } from '~/lib/people-directory'

const CompanyMembers = defineAsyncComponent(() => import('~/components/organisms/CompanyMembers.vue'))

defineProps<{
  canViewMembers: boolean
  membersState: {
    rows: CompanyEmployee[]
    loading: boolean
    more: boolean
    failure?: 'unavailable' | 'denied'
  }
  actor: string
  selected: Company
  states: Record<string, CompanySetup>
  memberMeta?: Record<string, AccountStatusMeta>
  memberMetaLoading?: boolean
  busy: string
  canDelete: boolean
  canUnlink: boolean
  unlinkNotice: string
  unlinkError: string
}>()

const emit = defineEmits<{
  setup: [member: CompanyEmployee]
  bulkSetup: [members: CompanyEmployee[]]
  unlink: [member: CompanyEmployee]
  bulkUnlink: [members: CompanyEmployee[]]
  remove: [member: CompanyEmployee]
  load: []
  refreshMeta: []
}>()
</script>

<template>
  <UAlert v-if="unlinkNotice" color="success" variant="subtle" role="status" :description="unlinkNotice" />
  <UAlert v-if="unlinkError" color="error" variant="subtle" role="alert" :description="unlinkError" />
  <CompanyMembers
    v-if="canViewMembers"
    v-bind="membersState"
    :actor="actor"
    :company="selected"
    :states="states"
    :member-meta="memberMeta"
    :member-meta-loading="memberMetaLoading"
    :busy="busy"
    :can-delete="canDelete"
    :can-unlink="canUnlink"
    @setup="emit('setup', $event)"
    @bulk-setup="emit('bulkSetup', $event)"
    @unlink="emit('unlink', $event)"
    @bulk-unlink="emit('bulkUnlink', $event)"
    @remove="emit('remove', $event)"
    @load="emit('load')"
    @refresh-meta="emit('refreshMeta')"
  />
</template>
