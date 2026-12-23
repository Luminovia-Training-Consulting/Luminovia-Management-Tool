<script setup lang="ts">
import { BookOpen, Building2, FileJson, Filter } from 'lucide-vue-next'
import { useRoute } from '#app'
import { computed, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { z } from 'zod'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CasePagination from '~/components/molecules/CasePagination.vue'
import EnquiryDetail from '~/components/templates/EnquiryDetail.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { fetchEnquiries, statuses, type Cursor } from '~/lib/enquiry-desk'
import { shortInstant } from '~/lib/review-command'

const route = useRoute()
const id = computed(() => String(route.params.id || ''))
const { permissions } = usePortalAuth()
const permitted = computed(() => permissions.value.includes('organisations.manage'))
const { request, online, refresh } = useScopedRpc(() => permitted.value && !id.value)
const term = ref('')
const status = ref('')
const filter = shallowRef({ term: '', status: '', pages: [null] as Cursor[] })
const page = computed(() => filter.value.pages.length)

watch(
  request,
  () => {
    term.value = status.value = ''
    filter.value = { term: '', status: '', pages: [null] }
  },
  { flush: 'sync' },
)

const {
  value: inbox,
  state,
  reload,
} = useScopedRead(
  request,
  () => (id.value ? '' : JSON.stringify(filter.value)),
  (rpc) =>
    fetchEnquiries(rpc, {
      term: filter.value.term,
      status: filter.value.status,
      cursor: filter.value.pages.at(-1) ?? null,
    }),
)

function search() {
  const next = { term: term.value.trim(), status: status.value, pages: [null] }
  if (JSON.stringify(next) === JSON.stringify(filter.value)) reload()
  else filter.value = next
}

function turn(next: boolean) {
  const pages = filter.value.pages
  if ((next && !inbox.value?.next) || (!next && pages.length === 1)) return
  filter.value = { ...filter.value, pages: next ? [...pages, inbox.value!.next] : pages.slice(0, -1) }
}

function statusVariant(value: keyof typeof statuses) {
  if (value === 'converted') return 'success'
  if (value === 'closed') return 'secondary'
  if (value === 'reviewing') return 'info'
  return 'warning'
}
</script>

<template>
  <AsyncState v-if="!permitted || (id && !z.uuid().safeParse(id).success)" state="denied" />
  <EnquiryDetail v-else-if="id" :id="id" />
  <div v-else class="grid gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      eyebrow="Kundenanfragen"
      title="Anfragen-Posteingang"
      description="Neue Schulungsanfragen sichten, zuweisen und in Kursentwürfe überführen. Unternehmen können Kurse und JSON-Daten auch selbst über Kurse bzw. Kursimport hochladen."
    >
      <template #actions>
        <Button variant="outline" size="sm" shape="pill" as-child>
          <RouterLink to="/courses">
            <BookOpen class="size-4" aria-hidden="true" />
            Kurse
          </RouterLink>
        </Button>
        <Button variant="outline" size="sm" shape="pill" as-child>
          <RouterLink to="/companies">
            <Building2 class="size-4" aria-hidden="true" />
            Unternehmen / Self-Service
          </RouterLink>
        </Button>
        <Button variant="outline" size="sm" shape="pill" as-child>
          <RouterLink to="/courses/exchange">
            <FileJson class="size-4" aria-hidden="true" />
            Kursimport &amp; Export
          </RouterLink>
        </Button>
      </template>
    </PageHeader>
    <Card accent="blue" class="rounded-2xl">
      <form
        role="search"
        class="grid items-end gap-3 md:grid-cols-[minmax(0,1fr)_minmax(12rem,16rem)_auto]"
        @submit.prevent="search"
      >
        <FieldLabel label="Unternehmen oder Thema">
          <SearchField v-model="term" label="Unternehmen oder Thema" maxlength="200" autocomplete="off" />
        </FieldLabel>
        <FieldLabel label="Status">
          <Select v-model="status">
            <option value="">Alle Anfragen</option>
            <option v-for="(label, key) in statuses" :key="key" :value="key">{{ label }}</option>
          </Select>
        </FieldLabel>
        <Button type="submit" shape="pill" :disabled="!request"><Filter aria-hidden="true" />Filtern</Button>
      </form>
    </Card>
    <AsyncState
      v-if="!online"
      state="unavailable"
      message="Anfragen sind nur online verfügbar."
      @retry="refresh"
    />
    <AsyncState v-else-if="!inbox" :state="state" @retry="reload" />
    <template v-else>
      <Card
        v-if="inbox.items.length"
        accent="lilac"
        class="divide-y divide-hairline/80 overflow-hidden rounded-2xl p-0"
      >
        <RouterLink
          v-for="row in inbox.items"
          :key="row.id"
          :to="'/enquiries/' + row.id"
          class="flex flex-wrap justify-between gap-3 px-5 py-4 transition-colors hover:bg-surface-muted/60"
        >
          <div class="grid min-w-0 gap-1 wrap-anywhere">
            <p class="text-sm text-muted-foreground">{{ row.company_name }}</p>
            <strong>{{ row.topic }}</strong>
            <span class="text-sm text-muted-foreground">{{
              row.responsible_name || 'Nicht zugewiesen'
            }}</span>
          </div>
          <div class="flex flex-col items-start gap-1 sm:items-end">
            <Badge :variant="statusVariant(row.status)">{{ statuses[row.status] }}</Badge>
            <time class="text-sm text-muted-foreground tabular-nums" :datetime="row.received_at">{{
              shortInstant(row.received_at)
            }}</time>
          </div>
        </RouterLink>
      </Card>
      <AsyncState v-else state="empty" message="Keine passenden Anfragen." />
      <CasePagination :page="page" :more="!!inbox.next" @previous="turn(false)" @next="turn(true)" />
    </template>
  </div>
</template>
