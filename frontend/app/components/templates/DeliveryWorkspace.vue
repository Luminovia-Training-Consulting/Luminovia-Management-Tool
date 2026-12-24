<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import LessonDirectory from '~/components/templates/LessonDirectory.vue'
import LessonRecord from '~/components/templates/LessonRecord.vue'
import LessonEvidence from '~/components/templates/LessonEvidence.vue'
import { useInstallation } from '~/composables/useInstallation'

const route = useRoute()
const { capabilities } = useInstallation()
const evidence = computed(
  () =>
    route.query.session !== undefined ||
    route.query.view === 'evidence' ||
    (route.query.log === undefined &&
      route.query.view !== 'log' &&
      Boolean(capabilities.value && !capabilities.value.lms)),
)
const target = computed(() => (evidence.value ? route.query.session : route.query.log))
const id = computed(() => z.uuid().safeParse(target.value).data?.toLowerCase())
const run = computed(() => z.uuid().safeParse(route.query.run).data)
</script>
<template>
  <section class="mx-auto grid max-w-5xl gap-6">
    <PageHeader
      :level="2"
      :accent="evidence ? 'mint' : 'peach'"
      :title="evidence ? 'Leistungsnachweise' : 'Unterrichtseinträge'"
      :description="
        evidence
          ? 'Durchführungsnachweise prüfen, bestätigen und als CSV exportieren.'
          : 'Klassenbucheinträge einsehen, pflegen und signieren.'
      "
    >
      <template #actions>
        <nav
          v-if="id || !evidence || capabilities?.lms"
          class="flex flex-wrap gap-2"
          aria-label="Durchführung"
        >
          <UButton
            v-if="id"
            :to="evidence ? '/delivery?view=evidence' : '/delivery?view=log'"
            color="neutral"
            variant="outline"
            icon="i-lucide-arrow-left"
            class="rounded-full"
          >
            Zur Übersicht
          </UButton>
          <UButton
            v-if="!evidence || capabilities?.lms"
            :to="evidence ? '/delivery?view=log' : '/delivery?view=evidence'"
            color="primary"
            variant="soft"
            :icon="evidence ? 'i-lucide-book-open' : 'i-lucide-clipboard-check'"
            class="rounded-full"
          >
            {{ evidence ? 'Klassenbuch' : 'Leistungsnachweise' }}
          </UButton>
        </nav>
      </template>
    </PageHeader>
    <LessonEvidence v-if="id && evidence" :key="id" :id="id" />
    <LessonRecord v-else-if="id" :key="id" :id="id" />
    <AsyncState v-else-if="target !== undefined || (route.query.run !== undefined && !run)" state="denied" />
    <LessonDirectory v-else :key="String(evidence) + run" :evidence="evidence" :run="run" />
  </section>
</template>
