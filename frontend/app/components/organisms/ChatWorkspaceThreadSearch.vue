<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { formatChatBodyPreview } from '~/components/molecules/ChatMessageRow.vue'
import { chatTime, type ChatError, type ChatMessage } from '~/lib/chat-history'

defineProps<{
  open: boolean
  loading: boolean
  error?: ChatError
  results: ChatMessage[]
  searchedTerm: string
  hasMore: boolean
  loadingMore: boolean
}>()

const search = defineModel<string>('search', { required: true })

const emit = defineEmits<{
  close: []
  retry: []
  'export-csv': []
  'export-json': []
  'select-hit': [messageId: string]
  'load-more': []
}>()
</script>

<template>
  <div
    v-if="open || search.trim()"
    class="flex items-center gap-1.5 border-b border-hairline/80 bg-card px-2.5 py-1.5 sm:gap-2 sm:px-3 sm:py-2"
  >
    <SearchField
      v-model="search"
      class="min-w-0 flex-1"
      label="Nachrichten im Gespräch durchsuchen"
      placeholder="Im Verlauf suchen"
    />
    <UButton size="sm" color="neutral" variant="ghost" class="shrink-0" @click="emit('close')"
      >Schließen</UButton
    >
  </div>
  <div
    v-if="search.trim()"
    class="max-h-56 overflow-y-auto border-b border-hairline/80 bg-surface-muted/40 p-2 text-sm"
    aria-label="Suchtreffer im Gespräch"
  >
    <AsyncState v-if="loading" state="loading" variant="rows" :count="2" />
    <AsyncState v-else-if="error && !results.length" :state="error" @retry="emit('retry')" />
    <p v-else-if="!results.length" class="px-2 py-1 text-xs text-muted-foreground" role="status">
      Keine Treffer für „{{ searchedTerm }}“.
    </p>
    <template v-else>
      <div class="flex flex-wrap items-center justify-between gap-2 px-2 pb-1.5">
        <UBadge
          color="neutral"
          variant="soft"
          class="bg-tone/15 text-tone tabular-nums ring-1 ring-inset ring-tone/30"
          >{{ results.length }} Treffer</UBadge
        >
        <div class="flex flex-wrap gap-1.5">
          <ExportButton format="csv" size="sm" @click="emit('export-csv')">CSV</ExportButton>
          <ExportButton format="json" size="sm" @click="emit('export-json')">JSON</ExportButton>
        </div>
      </div>
      <ul class="divide-y divide-hairline/80">
        <li v-for="hit in results" :key="hit.id" class="list-row-virtual py-1">
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            class="h-auto w-full justify-start gap-2 px-2 py-1.5 text-left whitespace-normal"
            @click="emit('select-hit', hit.id)"
          >
            <span class="grid min-w-0 flex-1 gap-0.5">
              <span class="text-xs font-semibold text-muted-foreground"
                >{{ hit.sender_name }} · {{ chatTime(hit.created_at) }}</span
              >
              <span class="line-clamp-2 font-normal wrap-anywhere">{{
                formatChatBodyPreview(hit.body)
              }}</span>
            </span>
          </UButton>
        </li>
      </ul>
      <AsyncState v-if="error" :state="error" @retry="emit('load-more')" />
      <div v-if="hasMore" class="flex justify-center pt-2">
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="loadingMore"
          @click="emit('load-more')"
        >
          {{ loadingMore ? 'Wird geladen …' : 'Ältere Treffer laden' }}
        </UButton>
      </div>
    </template>
  </div>
</template>
