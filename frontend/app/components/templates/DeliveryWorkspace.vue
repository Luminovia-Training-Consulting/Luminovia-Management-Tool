<script setup lang="ts">
import { ArrowLeft, BookOpen, ClipboardCheck } from 'lucide-vue-next'
import { computed } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import PageTitle from '~/components/atoms/PageTitle.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import LessonDirectory from '~/components/templates/LessonDirectory.vue'
import LessonRecord from '~/components/templates/LessonRecord.vue'
import LessonEvidence from '~/components/templates/LessonEvidence.vue'

const route = useRoute()
const evidence = computed(() => route.query.session !== undefined || route.query.view === 'evidence')
const target = computed(() => (evidence.value ? route.query.session : route.query.log))
const id = computed(() => z.uuid().safeParse(target.value).data?.toLowerCase())
const run = computed(() => z.uuid().safeParse(route.query.run).data)
</script>
<template>
  <section class="mx-auto grid max-w-5xl gap-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <PageTitle :title="evidence ? 'Leistungsnachweise' : 'Unterrichtseinträge'" :level="2" />
      <nav class="flex flex-wrap gap-2" aria-label="Durchführung">
        <Button v-if="id" variant="outline" as-child
          ><NuxtLink :to="evidence ? '/delivery?view=evidence' : '/delivery'"
            ><ArrowLeft aria-hidden="true" />Zur Übersicht</NuxtLink
          ></Button
        >
        <Button variant="outline" as-child
          ><NuxtLink :to="evidence ? '/delivery' : '/delivery?view=evidence'"
            ><BookOpen v-if="evidence" aria-hidden="true" /><ClipboardCheck v-else aria-hidden="true" />{{
              evidence ? 'Klassenbuch' : 'Leistungsnachweise'
            }}</NuxtLink
          ></Button
        >
      </nav>
    </header>
    <LessonEvidence v-if="id && evidence" :key="id" :id="id" />
    <LessonRecord v-else-if="id" :key="id" :id="id" />
    <AsyncState v-else-if="target !== undefined || (route.query.run !== undefined && !run)" state="denied" />
    <LessonDirectory v-else :key="String(evidence) + run" :evidence="evidence" :run="run" />
  </section>
</template>
