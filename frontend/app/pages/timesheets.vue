<script setup lang="ts">
import { useHead, useRoute } from '#imports'
import { computed, defineAsyncComponent } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'

const FinanceTimesheets = defineAsyncComponent(() => import('~/components/templates/FinanceTimesheets.vue'))

definePageMeta({ path: '/timesheets' })
useHead({ title: 'Stundennachweise' })
const route = useRoute()
const mode = computed<'personal' | 'staff'>(() => (route.query.scope === 'staff' ? 'staff' : 'personal'))
</script>

<template>
  <div class="space-y-5">
    <PageHeader :level="2" accent="yellow" eyebrow="Finanzen" title="Stundennachweise" />
    <FinanceTimesheets :mode="mode" />
  </div>
</template>
