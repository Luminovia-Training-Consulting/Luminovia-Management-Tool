<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import { ArrowLeft } from 'lucide-vue-next'
import ReadinessList from '~/components/templates/ReadinessList.vue'
const ReadinessCourse = defineAsyncComponent(() => import('~/components/templates/ReadinessCourse.vue'))
import PageHeader from '~/components/atoms/PageHeader.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

const route = useRoute()
const target = computed(() => route.params.id || route.query.run)
const id = computed(() => z.uuid().safeParse(target.value).data?.toLowerCase())
</script>
<template>
  <section class="mx-auto grid w-full max-w-5xl gap-4">
    <PageHeader
      :level="2"
      accent="mint"
      compact
      :title="id ? 'Vorbereitungsstand' : 'Kursvorbereitung'"
      description="Verbindliche Vorbereitung aus den aktuellen Kursdaten. Nur bestätigte Serverdaten zählen."
    >
      <template v-if="target" #actions>
        <Button variant="outline" size="sm" shape="pill" as-child
          ><NuxtLink to="/readiness"><ArrowLeft aria-hidden="true" />Alle Kurse</NuxtLink></Button
        >
      </template>
    </PageHeader>
    <ReadinessCourse v-if="id" :id="id" :key="id" />
    <AsyncState v-else-if="target" state="denied" />
    <ReadinessList v-else />
  </section>
</template>
