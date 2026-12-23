<script setup lang="ts">
import { useRoute } from '#app'
import { FileJson, Plus } from 'lucide-vue-next'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import TemplateRemovalNotices from '~/components/molecules/TemplateRemovalNotices.vue'
import TemplateDirectoryList from '~/components/organisms/TemplateDirectoryList.vue'
import TemplateDirectoryInspector from '~/components/templates/TemplateDirectoryInspector.vue'
import Button from '~/components/ui/Button.vue'
import { useTemplateDirectory } from '~/composables/templates/useTemplateDirectory'

const route = useRoute()

const {
  canPlan,
  canManage,
  roles,
  editor,
  search,
  rows,
  more,
  loading,
  listFailure,
  selected,
  pending,
  uncertain,
  reviewing,
  checking,
  saving,
  acknowledged,
  confirmation,
  plan,
  linked,
  reviewError,
  operationError,
  success,
  accessError,
  retry,
  owners,
  listItems,
  canShowActions,
  saved,
  cancelReview,
  select,
  load,
  removable,
  preview,
  confirm,
  execute,
} = useTemplateDirectory(() => (typeof route.query.search === 'string' ? route.query.search : ''))
</script>

<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-5" aria-label="Kursvorlagen">
      <PageHeader
        accent="lilac"
        :level="2"
        title="Kursvorlagen"
        description="Vorlagen anlegen, strukturieren und für neue Durchführungen wiederverwenden."
      >
        <template v-if="canManage" #actions>
          <Button shape="pill" :disabled="saving || reviewing" @click="editor = 'new'">
            <Plus aria-hidden="true" />
            Vorlage anlegen
          </Button>
          <Button variant="outline" shape="pill" as-child>
            <NuxtLink to="/courses/exchange">
              <FileJson aria-hidden="true" />
              JSON-Import / Export
            </NuxtLink>
          </Button>
        </template>
      </PageHeader>
      <SearchField
        v-model="search"
        label="Geladene Vorlagen durchsuchen"
        placeholder="Geladene Vorlagen durchsuchen"
      />
      <TemplateRemovalNotices
        :access-error="accessError"
        :success="success"
        :operation-error="operationError"
        :saving="saving"
        :uncertain="uncertain"
        :pending="pending"
        @retry-access="retry++"
        @retry-attempt="execute()"
        @resume="execute"
      />
      <TemplateDirectoryList
        :total="rows.length"
        :items="listItems"
        :selected-id="selected?.id"
        :loading="loading"
        :list-failure="listFailure"
        :more="more"
        :saving="saving"
        :owners="owners"
        @select="select"
        @review="preview"
        @load="load"
      />
    </section>
    <TemplateDirectoryInspector
      v-model:editor="editor"
      v-model:acknowledged="acknowledged"
      v-model:confirmation="confirmation"
      :selected="selected"
      :owners="owners"
      :roles="roles"
      :can-plan="canPlan"
      :show-actions="canShowActions"
      :reviewing="reviewing"
      :removable="selected ? removable(selected) : false"
      :saving="saving"
      :checking="checking"
      :plan="plan"
      :linked="linked"
      :review-error="reviewError"
      @deselect="select()"
      @confirm="confirm"
      @cancel-review="cancelReview"
      @preview="preview"
      @saved="saved"
    />
  </div>
</template>
