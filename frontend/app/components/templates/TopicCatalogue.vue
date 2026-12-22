<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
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
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Card from '~/components/ui/Card.vue'
import TopicTransfer from './TopicTransfer.vue'
const props = defineProps<{ ctx: AdminContext }>()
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
      <header
        class="flex flex-wrap items-center justify-between gap-3 rounded-3xl border surface-hero tone-peach p-5 shadow-xs"
      >
        <h1 class="font-display text-2xl font-semibold tracking-tight">Themen, Werkzeuge und Sprachen</h1>
        <Button v-if="manage" shape="pill" :disabled="busy" @click="show()">Eintrag hinzufügen</Button>
      </header>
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
      <p v-if="notice" role="status">{{ notice }}</p>
      <AsyncState v-if="state !== 'ready'" :state="state" @retry="retry++" />
      <AsyncState v-else-if="!items.length" state="empty" message="Keine passenden Einträge." />
      <template v-else>
        <p role="status" class="text-sm text-muted-foreground">
          {{ items.length }} Treffer
          {{ items.length === 500 ? '· Suche eingrenzen, maximal 500 Treffer' : '' }}
        </p>
        <Card
          v-for="item in items.slice(0, limit)"
          :key="item.id"
          accent="peach"
          class="grid gap-2 rounded-2xl p-4 text-sm wrap-anywhere"
        >
          <div class="flex flex-wrap justify-between gap-2">
            <h2 class="font-display font-semibold">{{ item.label_de }} · {{ item.label_en }}</h2>
            <span class="rounded-full bg-tone/15 px-2.5 py-0.5 text-xs font-semibold text-tone"
              >{{ topicLabels[item.kind] }} {{ item.archived_at ? '· Archiv' : '' }}</span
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
          </div>
        </Card>
        <Button v-if="items.length > limit" variant="outline" @click="limit += 30">Weitere anzeigen</Button>
      </template>
    </div>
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
          <label>Name (Deutsch)<Input v-model="draft.label_de" required maxlength="120" /></label>
          <label>Name (Englisch)<Input v-model="draft.label_en" required maxlength="120" /></label>
          <label
            >Art<Select v-model="draft.kind"
              ><option v-for="(label, key) in topicLabels" :key="key" :value="key">
                {{ label }}
              </option></Select
            ></label
          >
          <label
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
          <label>Aliasse, mit Komma getrennt<Input v-model="draft.aliases" maxlength="2500" /></label>
          <label>Beschreibung (Deutsch)<Textarea v-model="draft.description_de" maxlength="4000" /></label>
          <label>Beschreibung (Englisch)<Textarea v-model="draft.description_en" maxlength="4000" /></label>
        </template>
        <p v-if="warning" role="alert">{{ warning }}</p>
        <Button type="submit" :disabled="busy">{{ archive ? 'Änderung bestätigen' : 'Speichern' }}</Button>
      </form>
    </DetailInspector>
  </div>
</template>
