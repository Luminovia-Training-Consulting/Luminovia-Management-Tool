<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import CompanyListCard from '~/components/organisms/CompanyListCard.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import CompanyEdit from '~/components/templates/CompanyEdit.vue'
import CompanyInspectorBody from '~/components/templates/CompanyInspectorBody.vue'
import CompanySelfService from '~/components/templates/CompanySelfService.vue'
import CompanyTransfer from '~/components/templates/CompanyTransfer.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { useCompanyDirectory } from '~/composables/company/useCompanyDirectory'

const {
  session,
  permissions,
  search,
  selected,
  create,
  edit,
  contact,
  notice,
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
  setup,
} = useCompanyDirectory()
</script>

<template>
  <CompanySelfService v-if="!canView" />
  <div v-else class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-4" aria-label="Unternehmensverzeichnis">
      <SearchField
        v-model="search"
        label="Geladene Unternehmen durchsuchen"
        placeholder="Name, Ort oder Branche"
      />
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
          <p v-if="notice" role="status" class="text-sm">{{ notice }}</p>
          <Button v-if="!create" :disabled="page.loading" @click="create = true">Unternehmen anlegen</Button>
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
        <Badge :variant="selected.archived_at ? 'secondary' : 'success'">{{
          selected.archived_at ? 'Archiviert' : 'Aktiv'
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
        @cancel="closeEdit"
        @saved="saved"
        @start-edit="edit = true"
        @refresh-contacts="refreshContacts"
        @load-contacts="loadContacts"
        @edit-contact="contact = $event"
        @load-members="loadMembers"
        @setup="setup"
      />
    </DetailInspector>
  </div>
</template>
