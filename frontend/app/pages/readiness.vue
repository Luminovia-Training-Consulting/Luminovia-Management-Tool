<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import ReadinessList from '~/components/templates/ReadinessList.vue'
import ReadinessCourse from '~/components/templates/ReadinessCourse.vue'
import PageTitle from '~/components/atoms/PageTitle.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
definePageMeta({ path: '/readiness/:id?' })
const route = useRoute()
const target = computed(() => route.params.id || route.query.run)
const id = computed(() => z.uuid().safeParse(target.value).data?.toLowerCase())
</script>
<template>
  <section class="mx-auto grid max-w-5xl gap-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <PageTitle :title="id ? 'Vorbereitungsstand' : 'Kursübersicht'" :level="2" />
      <Button v-if="target" variant="outline" as-child
        ><NuxtLink to="/readiness">Alle Kurse</NuxtLink></Button
      >
    </header>
    <ReadinessCourse v-if="id" :id="id" :key="id" />
    <AsyncState v-else-if="target" state="denied" />
    <ReadinessList v-else />
  </section>
</template>
