<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue'
import { Star } from 'lucide-vue-next'
import {
  companyLecturers,
  companyFeedback,
  type CompanyLecturers,
  type CompanyFeedback,
  type PeopleContext,
} from '~/lib/people-details'
import { companyFailure } from '~/lib/company-directory'
import AsyncState from '~/components/molecules/AsyncState.vue'
import LecturerDirectLinks from '~/components/molecules/LecturerDirectLinks.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
const props = defineProps<{ ctx: PeopleContext; search: string }>()
const list = shallowRef<CompanyLecturers>()
const details = shallowRef<CompanyFeedback>()
const ratings = shallowRef<Record<string, { avg: string; count: number }>>({})
const selected = ref('')
const pages = shallowRef<string[]>([])
const reviews = shallowRef<string[]>([])
const failure = ref<'unavailable' | 'denied'>()
const unavailable = ref<'unavailable' | 'denied'>()
const reload = ref(0)
const refresh = ref(0)
function summarize(data: CompanyFeedback) {
  if (!data.reviews.length) return undefined
  const total = data.reviews.reduce((sum, item) => sum + item.score, 0)
  return {
    avg: (total / data.reviews.length).toLocaleString('de-DE', {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
    }),
    count: data.reviews.length,
  }
}
watch(
  () => props.search,
  () => {
    pages.value = []
  },
  { flush: 'sync' },
)
watch(
  [() => props.ctx, () => props.search, () => pages.value.at(-1), reload],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
    failure.value = undefined
    list.value = undefined
    selected.value = ''
    try {
      const result = await companyLecturers(
        { ...props.ctx, signal },
        props.search,
        pages.value.at(-1) ?? null,
      )
      if (!signal.aborted) list.value = result
    } catch (error) {
      if (!signal.aborted) failure.value = companyFailure(error)
    }
  },
  { immediate: true },
)
watch(
  selected,
  () => {
    reviews.value = []
  },
  { flush: 'sync' },
)
watch([selected, () => reviews.value.at(-1), refresh], async (_, __, cleanup) => {
  details.value = undefined
  unavailable.value = undefined
  if (!selected.value) return
  const ctrl = new AbortController()
  cleanup(() => ctrl.abort())
  const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
  try {
    const result = await companyFeedback(
      { ...props.ctx, signal },
      selected.value,
      reviews.value.at(-1) ?? null,
    )
    if (!signal.aborted) {
      details.value = result
      const summary = summarize(result)
      if (summary) ratings.value = { ...ratings.value, [selected.value]: summary }
    }
  } catch (error) {
    if (!signal.aborted) unavailable.value = companyFailure(error)
  }
})
</script>
<template>
  <AsyncState v-if="failure" :state="failure" @retry="reload++" />
  <AsyncState v-else-if="!list" state="loading" />
  <div v-else class="flex min-w-0 items-start gap-4 p-4">
    <div class="grid min-w-0 flex-1 gap-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <p class="text-sm text-muted-foreground">
          Aktive Lehrkräfte mit bestätigten Qualifikationen und anonymen Bewertungen
        </p>
        <Button as-child size="sm" variant="tinted" shape="pill">
          <NuxtLink to="/my-reviews">
            <Star class="size-4" aria-hidden="true" />
            Meine Bewertungen
          </NuxtLink>
        </Button>
      </div>
      <AsyncState v-if="!list.lecturers.length" state="empty" />
      <ul class="divide-y divide-hairline/80">
        <li v-for="row in list.lecturers" :key="row.id" class="flex items-center justify-between gap-2 py-1">
          <Button
            class="min-w-0 flex-1 justify-start whitespace-normal text-left wrap-anywhere"
            variant="ghost"
            shape="pill"
            :aria-expanded="selected === row.id"
            @click="selected = row.id"
            >{{ row.display_name || 'Lehrkraft' }}</Button
          >
          <Badge v-if="ratings[row.id]" variant="secondary" class="shrink-0 tabular-nums">
            <Star class="size-3.5" aria-hidden="true" />
            {{ ratings[row.id]!.avg }} / 5
          </Badge>
        </li>
      </ul>
      <div v-if="pages.length || list.next" class="flex flex-wrap gap-2">
        <Button variant="outline" shape="pill" :disabled="!pages.length" @click="pages = pages.slice(0, -1)"
          >Zurück</Button
        >
        <Button
          variant="outline"
          shape="pill"
          :disabled="!list.next || pages.includes(list.next)"
          @click="list.next && (pages = [...pages, list.next])"
          >Weiter</Button
        >
      </div>
    </div>
    <DetailInspector
      :open="!!selected"
      :title="list.lecturers.find((row) => row.id === selected)?.display_name || 'Lehrkraft'"
      @update:open="!$event && (selected = '')"
    >
      <template v-if="selected" #metadata>
        <Badge v-if="ratings[selected]" variant="secondary" class="tabular-nums">
          <Star class="size-3.5" aria-hidden="true" />
          {{ ratings[selected]!.avg }} / 5 ({{ ratings[selected]!.count }})
        </Badge>
        <LecturerDirectLinks :lecturer-id="selected" />
      </template>
      <AsyncState v-if="unavailable" :state="unavailable" @retry="refresh++" />
      <AsyncState v-else-if="!details" state="loading" />
      <template v-else>
        <p class="text-sm tabular-nums">
          Unterrichtszeit {{ details.lecturer.teaching_minutes.toLocaleString('de') }} Min.
        </p>
        <div v-if="details.qualifications.length" class="flex flex-wrap gap-2">
          <Badge
            v-for="topic in details.qualifications"
            :key="topic.id"
            variant="outline"
            class="whitespace-normal wrap-anywhere"
            >{{ topic.label_de || topic.label_en }}</Badge
          >
        </div>
        <h3 class="font-display font-semibold">Bewertungen</h3>
        <p v-if="!details.reviews.length" class="text-sm text-muted-foreground">
          Keine Bewertungen vorhanden.
        </p>
        <ul v-else class="divide-y divide-hairline/80">
          <li v-for="item in details.reviews" :key="item.id" class="flex justify-between gap-2 py-2 text-sm">
            <span>{{ item.rater_role === 'company' ? 'Unternehmen' : 'Teilnehmende' }}</span>
            <Badge variant="outline" class="tabular-nums">{{ item.score }} / 5</Badge>
          </li>
        </ul>
        <div v-if="reviews.length || details.next" class="flex flex-wrap gap-2">
          <Button
            variant="outline"
            shape="pill"
            :disabled="!reviews.length"
            @click="reviews = reviews.slice(0, -1)"
            >Zurück</Button
          >
          <Button
            variant="outline"
            shape="pill"
            :disabled="!details.next || reviews.includes(details.next)"
            @click="details.next && (reviews = [...reviews, details.next])"
            >Weiter</Button
          >
        </div>
      </template>
    </DetailInspector>
  </div>
</template>
