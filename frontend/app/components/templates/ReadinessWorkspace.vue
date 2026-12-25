<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import ReadinessList from '~/components/templates/ReadinessList.vue'
const ReadinessCourse = defineAsyncComponent(() => import('~/components/templates/ReadinessCourse.vue'))
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

const route = useRoute()
const target = computed(() => ('id' in route.params ? route.params.id : undefined) || route.query.run)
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
        <UButton
          to="/readiness"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-arrow-left"
          class="min-h-11 lg:min-h-9 rounded-full"
        >
          Alle Kurse
        </UButton>
      </template>
    </PageHeader>
    <ReadinessCourse v-if="id" :id="id" :key="id" />
    <AsyncState v-else-if="target" state="denied" />
    <ReadinessList v-else />
  </section>
</template>
