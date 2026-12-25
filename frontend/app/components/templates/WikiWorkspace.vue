<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import WikiPageList from '~/components/organisms/WikiPageList.vue'
import { useWikiWorkspace } from '~/composables/useWikiWorkspace'
import { portalCardClass } from '~/lib/tones'

const WikiPageView = defineAsyncComponent(() => import('~/components/organisms/WikiPageView.vue'))
const WikiPageEditor = defineAsyncComponent(() => import('~/components/organisms/WikiPageEditor.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const wiki = useWikiWorkspace()
</script>

<template>
  <section class="mx-auto max-w-6xl space-y-4 wrap-anywhere">
    <PageHeader
      :level="1"
      accent="blue"
      title="Wiki"
      description="Interne Wissensdatenbank mit Revisionen, Anhängen und verknüpften Kursvorlagen."
    >
      <template #actions>
        <UButton
          v-if="wiki.selectedId.value && !wiki.editorOpen.value"
          color="neutral"
          variant="outline"
          icon="i-lucide-list"
          class="rounded-full lg:hidden"
          @click="wiki.clearSelection"
        >
          Alle Seiten
        </UButton>
        <UButton
          v-if="wiki.access.value?.can_author && !wiki.editorOpen.value"
          color="primary"
          variant="solid"
          icon="i-lucide-file-plus-2"
          class="rounded-full"
          @click="wiki.openCreateEditor"
        >
          Neue Seite
        </UButton>
      </template>
    </PageHeader>

    <AsyncState
      v-if="wiki.redirecting.value || wiki.state.value === 'loading'"
      state="loading"
      variant="cards"
    />
    <AsyncState
      v-else-if="wiki.state.value === 'denied' || wiki.state.value === 'unavailable'"
      :state="wiki.state.value"
      @retry="wiki.retry"
    />

    <template v-else>
      <UAlert
        v-if="wiki.actionSuccess.value"
        color="success"
        variant="subtle"
        role="status"
        :title="wiki.actionSuccess.value"
      />
      <UAlert
        v-if="wiki.actionError.value"
        color="error"
        variant="subtle"
        role="alert"
        :title="wiki.actionError.value"
      />

      <div class="grid items-start gap-4 lg:grid-cols-[minmax(18rem,22rem)_minmax(0,1fr)]">
        <WikiPageList
          v-model:search="wiki.search.value"
          v-model:category-filter="wiki.categoryFilter.value"
          v-model:locale-filter="wiki.localeFilter.value"
          v-model:status-filter="wiki.statusFilter.value"
          :pages="wiki.filteredPages.value"
          :categories="wiki.categories.value"
          :selected-id="wiki.selectedId.value"
          :can-publish="wiki.canPublish.value"
          :include-archived="wiki.includeArchived.value"
          :app-locale="wiki.appLocale.value"
          :busy="wiki.busy.value"
          @filter="wiki.applyFilters"
          @select="wiki.selectPage"
          @create="wiki.openCreateEditor"
          @toggle-archived="wiki.toggleArchived"
        />

        <div class="min-w-0">
          <WikiPageEditor
            v-if="wiki.editorOpen.value"
            :mode="wiki.editorMode.value"
            :page="wiki.editorMode.value === 'edit' ? wiki.selectedPage.value : undefined"
            :categories="wiki.activeCategories.value"
            :attachments="wiki.attachments.value"
            :templates="wiki.templates.value"
            :template-choices="wiki.templateChoices.value"
            :can-publish="wiki.canPublish.value"
            :app-locale="wiki.appLocale.value"
            :busy="wiki.busy.value"
            :uploading="wiki.uploading.value"
            @cancel="wiki.closeEditor"
            @save="wiki.saveEditor"
            @upload-attachment="wiki.uploadAttachment"
            @remove-attachment="wiki.removeAttachment"
            @link-template="wiki.linkTemplate"
            @unlink-template="wiki.unlinkTemplate"
          />

          <AsyncState v-else-if="wiki.detailLoading.value" state="loading" variant="detail" />

          <UAlert
            v-else-if="wiki.detailError.value"
            color="error"
            variant="subtle"
            role="alert"
            :title="wiki.detailError.value"
          />

          <WikiPageView
            v-else-if="wiki.selectedPage.value"
            v-model:history-open="wiki.historyOpen.value"
            :page="wiki.selectedPage.value"
            :attachments="wiki.attachments.value"
            :templates="wiki.templates.value"
            :history="wiki.history.value"
            :history-loading="wiki.historyLoading.value"
            :history-error="wiki.historyError.value"
            :can-edit="wiki.canEditSelected.value"
            :can-publish="wiki.canPublish.value"
            :can-delete="wiki.canDeletePages.value"
            :app-locale="wiki.appLocale.value"
            :busy="wiki.busy.value"
            @edit="wiki.openEditEditor"
            @publish="wiki.publishSelected"
            @archive="wiki.archiveSelected"
            @restore="wiki.restoreSelected"
            @open-history="wiki.openHistory"
            @download="wiki.downloadAttachment"
            @delete="wiki.requestDeletePage"
            @back="wiki.clearSelection"
          />

          <UCard v-else :class="[portalCardClass(), 'rounded-2xl']" :ui="{ body: 'p-8 text-center' }">
            <div class="mx-auto flex max-w-md flex-col items-center gap-3">
              <UIcon name="i-lucide-book-open-text" class="size-8 text-muted-foreground" aria-hidden="true" />
              <p class="font-display text-lg font-semibold">Wikiseite auswählen</p>
              <p class="text-sm text-muted-foreground">
                Wähle links einen Eintrag aus oder erstelle eine neue Seite für die Wissensdatenbank.
              </p>
              <UButton
                v-if="wiki.access.value?.can_author"
                color="primary"
                variant="soft"
                icon="i-lucide-file-plus-2"
                @click="wiki.openCreateEditor"
              >
                Neue Seite erstellen
              </UButton>
            </div>
          </UCard>
        </div>
      </div>

      <PermanentDeletionDialog
        v-if="wiki.deleteDialogOpen.value && wiki.selectedPage.value && wiki.deleteCtx.value"
        :open="wiki.deleteDialogOpen.value"
        :ctx="wiki.deleteCtx.value"
        kind="wiki_page"
        :target-id="wiki.selectedPage.value.id"
        :target-label="wiki.selectedPage.value.title"
        @update:open="wiki.deleteDialogOpen.value = $event"
        @deleted="wiki.onPageDeleted"
      />
    </template>
  </section>
</template>
