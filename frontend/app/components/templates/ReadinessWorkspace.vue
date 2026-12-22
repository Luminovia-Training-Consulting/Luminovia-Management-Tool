<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import { ArrowLeft } from 'lucide-vue-next'
import ReadinessList from '~/components/templates/ReadinessList.vue'
import ReadinessCourse from '~/components/templates/ReadinessCourse.vue'
import PageTitle from '~/components/atoms/PageTitle.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

const route = useRoute()
const target = computed(() => route.params.id || route.query.run)
const id = computed(() => z.uuid().safeParse(target.value).data?.toLowerCase())
</script>
<template>
  <section class="mx-auto grid w-full max-w-5xl gap-5">
    <header
      class="flex flex-wrap items-end justify-between gap-4 rounded-3xl border border-hairline/90 bg-linear-to-br from-calendar-slate/20 via-card to-card p-6 shadow-xs sm:p-8"
    >
      <div class="grid gap-1">
        <PageTitle :title="id ? 'Vorbereitungsstand' : 'Kursübersicht'" :level="2" />
        <p class="text-sm text-muted-foreground">
          Verbindliche Vorbereitung aus den aktuellen Kursdaten. Nur bestätigte Serverdaten zählen.
        </p>
      </div>
      <Button v-if="target" variant="outline" class="rounded-full" as-child
        ><NuxtLink to="/readiness"><ArrowLeft aria-hidden="true" />Alle Kurse</NuxtLink></Button
      >
    </header>
    <ReadinessCourse v-if="id" :id="id" :key="id" />
    <AsyncState v-else-if="target" state="denied" />
    <ReadinessList v-else />
  </section>
</template>
