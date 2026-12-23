<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import CompanyListCard from '~/components/organisms/CompanyListCard.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
const CompanyEdit = defineAsyncComponent(() => import('~/components/templates/CompanyEdit.vue'))
import CompanyInspectorBody from '~/components/templates/CompanyInspectorBody.vue'
import CompanySelfService from '~/components/templates/CompanySelfService.vue'
const CompanyTransfer = defineAsyncComponent(() => import('~/components/templates/CompanyTransfer.vue'))
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'
import { useCompanyDirectory } from '~/composables/company/useCompanyDirectory'

const {
  session,
  permissions,
  search,
  statusFilter,
  blockedCount,
  selected,
  create,
  edit,
  contact,
  notice,
  blocking,
  blockError,
  canView,
  canViewMembers,
  states,
  busy,
  directory,
  detail,
  page,
  filtered,
  contacts,
  members,
  closeEdit,
  saved,
  refreshContacts,
  loadCompanies,
  loadContacts,
  loadMembers,
  toggleCompanyBlock,
  setup,
} = useCompanyDirectory()

const statusItems = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: 'Alle' },
  { value: 'active', label: 'Aktiv' },
  { value: 'blocked', label: blockedCount.value > 0 ? `Gesperrt (${blockedCount.value})` : 'Gesperrt' },
])

function onStatusChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'blocked') statusFilter.value = value
}
</script>

<template>
  <CompanySelfService v-if="!canView" />
  <div v-else class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-4" aria-label="Unternehmensverzeichnis">
      <PageHeader
        :level="2"
        accent="mint"
        title="Unternehmen"
        description="Kundenorganisationen durchsuchen, bearbeiten und Kontakte verwalten."
      />
      <Card accent="mint" class="flex flex-wrap items-center gap-3 rounded-2xl p-4">
        <SearchField
          v-model="search"
          class="min-w-56 flex-1"
          label="Geladene Unternehmen durchsuchen"
          placeholder="Name, Ort oder Branche"
        />
        <ToggleGroup
          :model-value="statusFilter"
          :items="statusItems"
          label="Unternehmensstatus filtern"
          @update:model-value="onStatusChange"
        />
      </Card>
      <CompanyListCard
        :filtered="filtered"
        :total-loaded="page.rows.length"
        :selected-id="selected?.id"
        :loading="page.loading"
        :failure="page.failure"
        :more="page.more"
        @select="selected = $event"
        @retry="loadCompanies"
        @load-more="loadCompanies"
      >
        <template #header-actions>
          <Alert v-if="notice" tone="success">{{ notice }}</Alert>
          <Button v-if="!create" shape="pill" :disabled="page.loading" @click="create = true"
            >Unternehmen anlegen</Button
          >
          <CompanyEdit v-else-if="directory" :ctx="directory" @cancel="closeEdit" @saved="saved" />
          <CompanyTransfer v-if="directory && !create" :ctx="directory" @changed="saved" />
        </template>
      </CompanyListCard>
    </section>
    <DetailInspector
      :open="!!selected"
      :title="selected?.name ?? 'Unternehmen'"
      :description="[selected?.city, selected?.country].filter(Boolean).join(', ')"
      wide
      @update:open="!$event && (selected = undefined)"
    >
      <template v-if="selected" #metadata>
        <Badge :variant="selected.archived_at ? 'destructive' : 'success'">{{
          selected.archived_at ? 'Gesperrt' : 'Aktiv'
        }}</Badge>
        <Badge v-for="tag in selected.tags" :key="tag" variant="outline" class="wrap-anywhere">{{
          tag
        }}</Badge>
      </template>
      <CompanyInspectorBody
        v-if="selected"
        :detail="detail"
        :selected="selected"
        :edit="edit"
        :contact="contact"
        :permissions="permissions"
        :actor="session?.user.id ?? ''"
        :can-view-members="canViewMembers"
        :contacts-state="contacts.props.value"
        :members-state="members.props.value"
        :states="states"
        :busy="busy"
        :blocking="blocking"
        :block-error="blockError"
        @cancel="closeEdit"
        @saved="saved"
        @start-edit="edit = true"
        @toggle-block="toggleCompanyBlock(selected)"
        @refresh-contacts="refreshContacts"
        @load-contacts="loadContacts"
        @edit-contact="contact = $event"
        @load-members="loadMembers"
        @setup="setup"
      />
    </DetailInspector>
  </div>
</template>
