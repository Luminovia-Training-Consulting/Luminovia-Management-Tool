<script setup lang="ts">
import { ref, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { lessonDetail, signLesson } from '~/lib/course-log'
import { courseTime } from '~/lib/course-library'
import { invalidatePortalQueries } from '~/lib/query-client'
import { portalCardClass } from '~/lib/tones'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
const props = defineProps<{ id: string }>()
const topic = ref('')
const description = ref('')
const preview = ref(false)
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => props.id,
  (ctx) => lessonDetail(ctx, props.id),
  { cacheKey: 'lesson:record' },
)
let initializedKey = ''
watch(
  value,
  (item) => {
    if (!item) {
      initializedKey = ''
      return
    }
    const nextKey = `${item.session_id}:${item.signed?.revision ?? 'none'}`
    if (nextKey === initializedKey) return
    initializedKey = nextKey
    topic.value = item.signed?.topic ?? ''
    description.value = item.signed?.description ?? ''
    preview.value = false
  },
  { immediate: true },
)
function sign() {
  if (!preview.value) return
  void save(async (ctx, item) => {
    await signLesson(ctx, item, topic.value, description.value)
    invalidatePortalQueries('cq:')
    invalidatePortalQueries('course-')
  }, 'Eintrag signiert.')
}
</script>
<template>
  <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
  <AsyncState v-if="!value" :state="status" @retry="reload" />
  <UCard
    v-else
    :class="[portalCardClass({ accent: 'peach' }), 'min-w-0 rounded-2xl wrap-anywhere text-sm']"
    :ui="{ body: 'grid min-w-0 gap-4' }"
  >
    <header>
      <h2 class="font-display text-lg font-semibold">{{ value.title }}</h2>
      <p>
        {{ value.lecturer_name }} · {{ courseTime(value.scheduled_start, value.time_zone) }} –
        {{ courseTime(value.scheduled_end, value.time_zone) }} · {{ value.time_zone }}
      </p>
    </header>
    <section v-if="value.signed" class="grid gap-1 border-t border-hairline/80 pt-3">
      <h3 class="font-display font-semibold">{{ value.signed.topic }}</h3>
      <p class="whitespace-pre-wrap">{{ value.signed.description }}</p>
      <p class="text-muted">
        Signiert von {{ value.signed.lecturer_name }} ·
        {{ courseTime(value.signed.signed_at, value.time_zone) }} · Version {{ value.signed.revision }}
      </p>
    </section>
    <form
      v-if="value.can_sign && value.expected_revision !== null"
      class="grid gap-3 border-t border-hairline/80 pt-3"
      @submit.prevent="preview = true"
    >
      <fieldset :disabled="busy || !!warning" class="grid min-w-0 gap-3">
        <template v-if="preview"
          ><h3 class="font-display font-semibold">Eintrag verbindlich signieren?</h3>
          <p>{{ topic }}</p>
          <p class="whitespace-pre-wrap">{{ description }}</p>
          <p>Die Signatur wird mit deinem Konto und dem aktuellen Zeitpunkt gespeichert.</p>
          <div class="flex flex-wrap gap-2">
            <UButton type="button" color="primary" variant="solid" class="rounded-full" @click="sign"
              >Jetzt signieren</UButton
            ><UButton
              type="button"
              color="neutral"
              variant="outline"
              class="rounded-full"
              @click="preview = false"
              >Zurück</UButton
            >
          </div></template
        >
        <template v-else
          ><label class="grid gap-1 text-sm"
            >Thema<UInput
              :model-value="topic"
              required
              maxlength="200"
              class="w-full"
              @update:model-value="topic = String($event ?? '')"
          /></label>
          <label class="grid gap-1 text-sm"
            >Unterrichtsinhalt<UTextarea
              v-model="description"
              :rows="6"
              required
              maxlength="4000"
              class="w-full"
          /></label>
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="justify-self-start rounded-full"
            :disabled="!topic.trim() || !description.trim()"
            >Eintrag prüfen</UButton
          ></template
        >
      </fieldset>
    </form>
    <PortalDisclosure v-if="value.history.length" label="Versionsverlauf">
      <article
        v-for="entry in value.history"
        :key="entry.revision"
        class="mt-3 border-t border-hairline/80 pt-3"
      >
        <p>
          {{ entry.revision }} · {{ entry.lecturer_name }} ·
          {{ courseTime(entry.signed_at, entry.time_zone) }}
        </p>
        <h3 class="font-display font-semibold">{{ entry.topic }}</h3>
        <p class="whitespace-pre-wrap">{{ entry.description }}</p>
      </article>
    </PortalDisclosure>
  </UCard>
</template>
