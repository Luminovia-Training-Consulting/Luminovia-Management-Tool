<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import TopicLecturerAssign from '~/components/templates/TopicLecturerAssign.vue'
import { deletionAccess } from '~/lib/entity-removal'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { readTopics } from '~/lib/profile'
import {
  catalogue,
  archiveTopic,
  saveTopic,
  topicLabels,
  topicError,
  topicDraft,
  type TaxonomyTopic,
} from '~/lib/topics'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Card from '~/components/ui/Card.vue'
import TopicTransfer from './TopicTransfer.vue'
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const props = defineProps<{ ctx: AdminContext }>()
const assigning = shallowRef<TaxonomyTopic>()
const canAssign = computed(
  () =>
    props.ctx.permissions.includes('users.manage') &&
    props.ctx.permissions.includes('qualifications.verify') &&
    props.ctx.permissions.includes('users.roles.manage') &&
    props.ctx.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management'),
)
const canDelete = ref(false)
const deleting = shallowRef<TaxonomyTopic>()
void deletionAccess(props.ctx)
  .then((access) => {
    if (!props.ctx.signal.aborted) canDelete.value = access.can_admin && access.kinds.includes('topic')
  })
  .catch(() => {})
const manage = computed(() => props.ctx.permissions.includes('taxonomy.manage'))
const search = ref(''),
  kind = ref(''),
  archived = ref(false),
  retry = ref(0),
  limit = ref(30)
const items = shallowRef<TaxonomyTopic[]>([]),
  state = ref<'loading' | 'unavailable' | 'denied' | 'ready'>('loading')
const parents = shallowRef<Awaited<ReturnType<typeof readTopics>>>([])
const selected = shallowRef<TaxonomyTopic>(),
  draft = ref(topicDraft()),
  open = ref(false),
  archive = ref(false),
  busy = ref(false),
  notice = ref(''),
  warning = ref('')
watch(
  [search, kind, archived, retry],
  (_, __, cleanup) => {
    const cancel = new AbortController()
    const ctx = { ...props.ctx, signal: AbortSignal.any([cancel.signal, props.ctx.signal]) }
    state.value = 'loading'
    items.value = []
    limit.value = 30
    const timer = setTimeout(
      async () => {
        try {
          const rows = await catalogue(ctx, search.value, kind.value, archived.value)
          if (ctx.signal.aborted) return
          items.value = rows
          state.value = 'ready'
        } catch (error) {
          if (!ctx.signal.aborted) state.value = adminFailure(error)
        }
      },
      search.value ? 240 : 0,
    )
    cleanup(() => {
      cancel.abort()
      clearTimeout(timer)
    })
  },
  { immediate: true },
)
async function show(row?: TaxonomyTopic, toggle = false) {
  if (busy.value) return
  notice.value = ''
  warning.value = ''
  busy.value = true
  try {
    if (!toggle) {
      draft.value = topicDraft(row)
      parents.value = await readTopics(props.ctx.client, props.ctx.session, props.ctx.signal, true)
    }
    selected.value = row
    archive.value = toggle
    open.value = true
  } catch (e) {
    notice.value = topicError(e)
  } finally {
    busy.value = false
  }
}
async function submit() {
  if (busy.value) return
  busy.value = true
  warning.value = ''
  try {
    if (archive.value && selected.value) await archiveTopic(props.ctx, selected.value)
    else await saveTopic(props.ctx, selected.value, draft.value)
    open.value = false
    notice.value = 'Änderung gespeichert.'
    retry.value++
  } catch (e) {
    warning.value = topicError(e)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <div class="flex items-start gap-5">
    <div class="min-w-0 flex-1 space-y-4">
      <PageHeader :level="2" accent="peach" title="Themen, Werkzeuge und Sprachen">
        <template #actions>
          <Button v-if="manage" variant="brand" shape="pill" :disabled="busy" @click="show()"
            >Eintrag hinzufügen</Button
          >
        </template>
      </PageHeader>
      <div class="grid items-center gap-3 md:grid-cols-[1fr_12rem_auto]">
        <SearchField
          v-model="search"
          label="Katalog durchsuchen"
          placeholder="Name oder Alias"
          maxlength="120"
        />
        <Select v-model="kind" aria-label="Art filtern"
          ><option value="">Alle Arten</option>
          <option v-for="(label, key) in topicLabels" :key="key" :value="key">{{ label }}</option></Select
        >
        <Checkbox v-if="manage" v-model="archived">Mit Archiv</Checkbox>
      </div>
      <TopicTransfer v-if="manage" :ctx="ctx" :items="items" @changed="retry++" />
      <Alert v-if="notice" tone="info">{{ notice }}</Alert>
      <AsyncState v-if="state !== 'ready'" :state="state" @retry="retry++" />
      <AsyncState v-else-if="!items.length" state="empty" message="Keine passenden Einträge." />
      <template v-else>
        <p role="status" class="text-sm text-muted-foreground tabular-nums">
          {{ items.length }} Treffer
          {{ items.length === 500 ? '· Suche eingrenzen, maximal 500 Treffer' : '' }}
        </p>
        <Card
          v-for="item in items.slice(0, limit)"
          :key="item.id"
          accent="peach"
          class="grid gap-2 rounded-2xl p-4 text-sm wrap-anywhere"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h3 class="font-display text-base font-semibold">{{ item.label_de }} · {{ item.label_en }}</h3>
            <Badge :variant="item.archived_at ? 'neutral' : 'tone'"
              >{{ topicLabels[item.kind] }} {{ item.archived_at ? '· Archiv' : '' }}</Badge
            >
          </div>
          <p v-if="item.aliases.length" class="text-muted-foreground">{{ item.aliases.join(' · ') }}</p>
          <p v-if="item.description_de || item.description_en">
            {{ item.description_de || item.description_en }}
          </p>
          <NuxtLink
            v-for="course in item.related_courses"
            :key="course.id"
            class="underline"
            :to="{ path: '/courses', query: { template: course.id } }"
            >{{ course.title }}</NuxtLink
          >
          <div v-if="manage" class="flex flex-wrap gap-2">
            <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="show(item)"
              >Bearbeiten</Button
            >
            <Button variant="ghost" size="sm" shape="pill" :disabled="busy" @click="show(item, true)">{{
              item.archived_at ? 'Wiederherstellen' : 'Archivieren'
            }}</Button>
            <Button
              v-if="canAssign && !item.archived_at"
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="busy"
              @click="assigning = item"
              >Dozent:in zuordnen</Button
            >
            <Button
              v-if="canDelete"
              variant="destructive"
              size="sm"
              shape="pill"
              :disabled="busy"
              @click="deleting = item"
              >Endgültig löschen</Button
            >
          </div>
        </Card>
        <InfiniteSentinel v-if="items.length > limit" :key="limit" @visible="limit += 30" />
      </template>
    </div>
    <TopicLecturerAssign
      v-if="assigning"
      :open="!!assigning"
      :ctx="ctx"
      :topic="assigning"
      @update:open="(value: boolean) => !value && (assigning = undefined)"
    />
    <PermanentDeletionDialog
      v-if="deleting"
      :open="!!deleting"
      :ctx="ctx"
      kind="topic"
      :target-id="deleting.id"
      :target-label="deleting.label_de"
      @update:open="(value: boolean) => !value && (deleting = undefined)"
      @deleted="
        () => {
          deleting = undefined
          notice = 'Thema endgültig gelöscht.'
          retry++
        }
      "
    />
    <DetailInspector
      v-if="manage"
      v-model:open="open"
      :title="archive ? 'Archivstatus ändern' : selected ? 'Eintrag bearbeiten' : 'Neuer Eintrag'"
    >
      <form class="grid gap-3 text-sm" @submit.prevent="submit">
        <p v-if="archive">
          {{ selected?.label_de }} {{ selected?.archived_at ? 'wiederherstellen' : 'archivieren' }}?
          Bestehende Verknüpfungen bleiben erhalten.
        </p>
        <template v-else>
          <label class="grid gap-1 text-sm font-medium"
            >Name (Deutsch)<Input v-model="draft.label_de" required maxlength="120"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Name (Englisch)<Input v-model="draft.label_en" required maxlength="120"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Art<Select v-model="draft.kind"
              ><option v-for="(label, key) in topicLabels" :key="key" :value="key">
                {{ label }}
              </option></Select
            ></label
          >
          <label class="grid gap-1 text-sm font-medium"
            >Übergeordnet<Select v-model="draft.parent_id"
              ><option value="">Kein Eintrag</option>
              <option
                v-for="parent in parents.filter(
                  (p) => p.id !== selected?.id && (!p.archived_at || p.id === selected?.parent_id),
                )"
                :key="parent.id"
                :value="parent.id"
              >
                {{ parent.label_de }}
              </option></Select
            ></label
          >
          <label class="grid gap-1 text-sm font-medium"
            >Aliasse, mit Komma getrennt<Input v-model="draft.aliases" maxlength="2500"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Beschreibung (Deutsch)<Textarea v-model="draft.description_de" maxlength="4000"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Beschreibung (Englisch)<Textarea v-model="draft.description_en" maxlength="4000"
          /></label>
        </template>
        <Alert v-if="warning" tone="destructive">{{ warning }}</Alert>
        <div class="flex flex-wrap gap-2">
          <Button type="submit" shape="pill" :disabled="busy">{{
            archive ? 'Änderung bestätigen' : 'Speichern'
          }}</Button>
          <Button type="button" variant="outline" shape="pill" :disabled="busy" @click="open = false"
            >Abbrechen</Button
          >
        </div>
      </form>
    </DetailInspector>
  </div>
</template>
