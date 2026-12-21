<script setup lang="ts">
import { ChevronRight } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import OrderHistorySection from '~/components/molecules/OrderHistorySection.vue'
import OrderListHeader from '~/components/molecules/OrderListHeader.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import OrderActivity from '~/components/organisms/OrderActivity.vue'
import OrderDetails from '~/components/organisms/OrderDetails.vue'
import AssignmentCompensation from '~/components/templates/AssignmentCompensation.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useOrdersWorkspace } from '~/composables/useOrdersWorkspace'

const {
  month,
  monthLabel,
  query,
  rows,
  filtered,
  selected,
  historyOpen,
  historyPage,
  historyRows,
  historyMore,
  historyStatus,
  historyRetry,
  allocation,
  activity,
  withdrawalError,
  receipt,
  files,
  refresh,
  retry,
  status,
  detailError,
  fileError,
  pending,
  failed,
  canManageJobs,
  currentUserId,
  choose,
  upcoming,
  move,
  withdraw,
  download,
} = useOrdersWorkspace()
</script>

<template>
  <div class="flex items-start gap-5">
    <Card class="min-w-0 flex-1 overflow-hidden p-0">
      <OrderListHeader
        v-model:query="query"
        :receipt="receipt"
        :month="month"
        :month-label="monthLabel"
        :show-limit-notice="!month && rows.length === 100"
        @refresh="refresh++"
        @upcoming="upcoming"
        @move="move"
      />
      <AsyncState v-if="status" :state="status" @retry="refresh++" />
      <AsyncState
        v-else-if="!filtered.length"
        state="empty"
        message="Keine bestätigten Aufträge für diese Auswahl."
      />
      <ul v-else class="divide-y">
        <li v-for="order in filtered" :key="order.id">
          <Button
            variant="ghost"
            class="w-full justify-between rounded-none px-5 py-4 text-left whitespace-normal"
            :aria-pressed="selected?.id === order.id"
            @click="choose(order.id)"
          >
            <span class="min-w-0 wrap-anywhere">{{ order.title }}</span><ChevronRight
              aria-hidden="true"
              class="shrink-0"
            />
          </Button>
        </li>
      </ul>
      <OrderHistorySection
        v-if="!status"
        :open="historyOpen"
        :can-manage-jobs="canManageJobs"
        :status="historyStatus"
        :rows="historyRows"
        :page="historyPage"
        :more="historyMore"
        @toggle="historyOpen = !historyOpen"
        @retry="historyRetry++"
        @page-change="historyPage += $event"
      />
    </Card>
    <DetailInspector
      :open="!!selected"
      :title="selected?.title ?? 'Auftrag'"
      @update:open="
        (open) => {
          if (!open) choose()
        }
      "
    >
      <AsyncState v-if="detailError" :state="detailError" @retry="retry++" />
      <template v-else-if="allocation">
        <OrderDetails
          :allocation="allocation"
          :files="files"
          :file-error="fileError"
          :pending="pending"
          :failed="failed"
          @retry="retry++"
          @download="download"
        />
        <AssignmentCompensation
          v-if="allocation.lecturer_id === currentUserId"
          :key="allocation.id"
          :claim="allocation.id"
        />
        <OrderActivity
          v-if="activity"
          :context="activity.context"
          :withdrawal="activity.withdrawal"
          :busy="!!pending"
          :failure="withdrawalError"
          @withdraw="withdraw"
          @retry="retry++"
        />
        <AsyncState v-else state="loading" />
      </template>
      <AsyncState v-else state="loading" />
    </DetailInspector>
  </div>
</template>
