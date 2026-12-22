<script setup lang="ts">
import { RouterLink } from 'vue-router'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { releaseStatus, type fetchWithdrawals } from '~/lib/assignment-changes'
import { shortInstant } from '~/lib/review-command'

defineProps<{
  withdrawals?: Awaited<ReturnType<typeof fetchWithdrawals>>
  state: 'loading' | 'unavailable' | 'denied' | 'empty'
  manage: boolean
}>()

const emit = defineEmits<{ retry: [] }>()
</script>

<template>
  <AsyncState v-if="!withdrawals" :state="state" @retry="emit('retry')" />
  <AsyncState v-else-if="!withdrawals.items.length" state="empty" message="Keine Rücktrittsanfragen." />
  <template v-else>
    <Card
      v-for="w in withdrawals.items"
      :key="w.id"
      accent="peach"
      class="flex flex-wrap justify-between gap-3 rounded-2xl"
    >
      <div class="min-w-0 wrap-anywhere">
        <Badge>{{ releaseStatus[w.status] }}</Badge>
        <h3 class="mt-2 font-semibold">{{ w.job_title }}</h3>
        <p class="text-sm text-muted-foreground">{{ w.lecturer_name }} · {{ shortInstant(w.created_at) }}</p>
      </div>
      <Button as-child variant="outline" shape="pill">
        <RouterLink
          :to="
            w.can_review && manage
              ? { path: '/job-board', query: { job: w.job_id, withdrawal: w.id } }
              : { path: '/orders', query: { job: w.job_id } }
          "
          >Auftrag öffnen</RouterLink
        >
      </Button>
    </Card>
  </template>
</template>
