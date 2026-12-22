<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import TemplateRemovalNotices from '~/components/molecules/TemplateRemovalNotices.vue'
import TemplateDirectoryList from '~/components/organisms/TemplateDirectoryList.vue'
import TemplateDirectoryInspector from '~/components/templates/TemplateDirectoryInspector.vue'
import Button from '~/components/ui/Button.vue'
import { useTemplateDirectory } from '~/composables/templates/useTemplateDirectory'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { mayPlan } from '~/lib/course-planning'

const {
  permissions,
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
} = useTemplateDirectory()

const { roles } = useSessionRoles(() => !mayPlan(permissions.value))
const isCompany = computed(() => roles.value.includes('client'))
</script>

<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-4" aria-label="Kursvorlagen">
      <div v-if="mayPlan(permissions) || isCompany" class="flex flex-wrap gap-2">
        <Button v-if="mayPlan(permissions)" :disabled="saving || reviewing" @click="editor = 'new'"
          >Vorlage anlegen</Button
        >
        <Button variant="outline" as-child>
          <NuxtLink to="/courses/exchange">JSON-Import / Export</NuxtLink>
        </Button>
      </div>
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
