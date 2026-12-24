<script setup lang="ts">
import { toRef } from 'vue'
import type { ScopedRpc } from '~/lib/scoped-rpc'
import { readPersonalMonth } from '~/lib/dashboard-month'
import { useScopedRead } from '~/composables/useScopedRead'
import MonthReport from '~/components/organisms/MonthReport.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ request: ScopedRpc }>()
const { value, state, reload } = useScopedRead(
  toRef(props, 'request'),
  () => 'month',
  (rpc) => readPersonalMonth(rpc),
  300_000,
  { cacheKey: 'dashboard:personal-month' },
)
</script>
<template>
  <MonthReport v-if="value" :report="value" />
  <AsyncState v-else :state="state" @retry="reload" />
</template>
