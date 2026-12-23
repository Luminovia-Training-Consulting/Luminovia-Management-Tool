<script setup lang="ts">
import { ArrowLeft, BookOpen, ClipboardCheck } from 'lucide-vue-next'
import { computed } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Button from '~/components/ui/Button.vue'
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
          <Button v-if="id" variant="outline" shape="pill" as-child
            ><NuxtLink :to="evidence ? '/delivery?view=evidence' : '/delivery?view=log'"
              ><ArrowLeft aria-hidden="true" />Zur Übersicht</NuxtLink
            ></Button
          >
          <Button v-if="!evidence || capabilities?.lms" variant="tinted" shape="pill" as-child
            ><NuxtLink :to="evidence ? '/delivery?view=log' : '/delivery?view=evidence'"
              ><BookOpen v-if="evidence" aria-hidden="true" /><ClipboardCheck v-else aria-hidden="true" />{{
                evidence ? 'Klassenbuch' : 'Leistungsnachweise'
              }}</NuxtLink
            ></Button
          >
        </nav>
      </template>
    </PageHeader>
    <LessonEvidence v-if="id && evidence" :key="id" :id="id" />
    <LessonRecord v-else-if="id" :key="id" :id="id" />
    <AsyncState v-else-if="target !== undefined || (route.query.run !== undefined && !run)" state="denied" />
    <LessonDirectory v-else :key="String(evidence) + run" :evidence="evidence" :run="run" />
  </section>
</template>
