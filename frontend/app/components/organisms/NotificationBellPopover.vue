<script setup lang="ts">
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { pickText, type AppLocale } from '~/lib/i18n'
import type { NotificationItem } from '~/lib/notifications'

const props = withDefaults(
  defineProps<{
    unreadCount: number
    items: readonly NotificationItem[]
    unreadOnly: boolean
    quietActive?: boolean
    attentionCount?: number
    loading?: boolean
    busy?: boolean
    locale?: AppLocale
    label: string
  }>(),
  {
    quietActive: false,
    attentionCount: 0,
    loading: false,
    busy: false,
    locale: 'de',
  },
)

const emit = defineEmits<{
  open: []
  toggleUnread: []
  markRead: [id: string, read: boolean]
  markAllRead: []
}>()

const open = ref(false)

function onOpenChange(next: boolean) {
  open.value = next
  if (next) emit('open')
}

function formatTime(value: string): string {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return ''
  const tag = props.locale === 'en' ? 'en-GB' : 'de-DE'
  return getDateTimeFormatter(tag, { dateStyle: 'short', timeStyle: 'short' }).format(date)
}

const titleText = computed(() => pickText(props.locale, 'Benachrichtigungen', 'Notifications'))
const allText = computed(() => pickText(props.locale, 'Alle', 'All'))
const unreadText = computed(() => pickText(props.locale, 'Ungelesen', 'Unread'))
const markAllText = computed(() => pickText(props.locale, 'Alle gelesen', 'Mark all read'))
const viewAllText = computed(() => pickText(props.locale, 'Alle anzeigen', 'View all'))
const emptyText = computed(() =>
  props.unreadOnly
    ? pickText(props.locale, 'Keine ungelesenen Nachrichten.', 'No unread notifications.')
    : pickText(props.locale, 'Keine Benachrichtigungen.', 'No notifications.'),
)
const loadingText = computed(() => pickText(props.locale, 'Wird geladen …', 'Loading …'))
const quietText = computed(() =>
  pickText(
    props.locale,
    `Ruhezeit · ${props.attentionCount} dringend`,
    `Quiet hours · ${props.attentionCount} urgent`,
  ),
)

function markItemReadIfUnread(item: NotificationItem) {
  if (!item.read_at) emit('markRead', item.id, true)
}

function onRowClick(event: MouseEvent, item: NotificationItem) {
  const target = event.target instanceof Element ? event.target : null
  if (target?.closest('button')) return
  markItemReadIfUnread(item)
  if (
    target?.closest('a') &&
    !event.metaKey &&
    !event.ctrlKey &&
    !event.shiftKey &&
    !event.altKey &&
    event.button === 0
  ) {
    open.value = false
  }
}

function onItemAuxClick(event: MouseEvent, item: NotificationItem) {
  const target = event.target instanceof Element ? event.target : null
  if (target?.closest('button')) return
  if (event.button === 1) markItemReadIfUnread(item)
}

function closePopover() {
  open.value = false
}
</script>

<template>
  <UPopover
    :open="open"
    :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
    :ui="{ content: 'w-[min(23rem,calc(100vw-2rem))] overflow-hidden rounded-2xl p-0' }"
    @update:open="onOpenChange"
  >
    <UButton
      type="button"
      color="primary"
      variant="soft"
      size="md"
      square
      class="relative size-11 justify-center rounded-xl ring-1 ring-inset ring-primary/25 [&_svg]:size-5"
      :aria-label="label"
      :title="label"
    >
      <UIcon name="i-lucide-bell" class="size-5" aria-hidden="true" />
      <span
        v-if="unreadCount > 0"
        aria-hidden="true"
        class="absolute -end-1 -top-1 grid h-4.5 min-w-4.5 place-items-center rounded-full bg-error px-1 text-[0.625rem] font-semibold leading-none text-inverted ring-2 ring-surface tabular-nums"
      >
        {{ unreadCount > 99 ? '99+' : unreadCount }}
      </span>
    </UButton>

    <template #content>
      <div v-if="open" class="grid">
        <div class="grid gap-2.5 bg-surface-muted/40 px-4 py-3">
          <div class="flex items-center justify-between gap-2">
            <div class="flex min-w-0 items-center gap-2">
              <h2 class="truncate font-display text-sm font-semibold text-default">{{ titleText }}</h2>
              <UBadge v-if="unreadCount > 0" color="primary" variant="subtle" class="tabular-nums">
                {{ unreadCount > 99 ? '99+' : unreadCount }}
              </UBadge>
            </div>
            <UButton
              v-if="unreadCount > 0"
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              icon="i-lucide-check-check"
              :ui="{ leadingIcon: 'size-3.5' }"
              class="h-7 min-h-7 shrink-0 gap-1 rounded-full px-2 text-xs"
              :disabled="busy"
              @click="emit('markAllRead')"
            >
              {{ markAllText }}
            </UButton>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-1" role="group" :aria-label="titleText">
              <UButton
                type="button"
                size="sm"
                :color="!unreadOnly ? 'primary' : 'neutral'"
                :variant="!unreadOnly ? 'soft' : 'ghost'"
                class="h-7 min-h-7 rounded-full px-2.5 text-xs"
                :class="!unreadOnly && 'ring-1 ring-inset ring-primary/25'"
                :aria-pressed="!unreadOnly"
                :disabled="loading"
                @click="unreadOnly && emit('toggleUnread')"
              >
                {{ allText }}
              </UButton>
              <UButton
                type="button"
                size="sm"
                :color="unreadOnly ? 'primary' : 'neutral'"
                :variant="unreadOnly ? 'soft' : 'ghost'"
                class="h-7 min-h-7 rounded-full px-2.5 text-xs"
                :class="unreadOnly && 'ring-1 ring-inset ring-primary/25'"
                :aria-pressed="unreadOnly"
                :disabled="loading"
                @click="!unreadOnly && emit('toggleUnread')"
              >
                {{ unreadText }}
              </UButton>
            </div>
            <UBadge
              v-if="quietActive"
              color="warning"
              variant="subtle"
              icon="i-lucide-clock"
              :ui="{ leadingIcon: 'size-3' }"
              class="gap-1 text-[0.6875rem]"
            >
              {{ quietText }}
            </UBadge>
          </div>
        </div>

        <USeparator />

        <div class="max-h-80 overflow-y-auto overscroll-contain">
          <p v-if="loading && !items.length" role="status" class="px-4 py-6 text-center text-xs text-muted">
            {{ loadingText }}
          </p>
          <p v-else-if="!items.length" class="px-4 py-6 text-center text-xs text-muted">
            {{ emptyText }}
          </p>
          <ul v-else class="divide-y divide-hairline/70">
            <li
              v-for="item in items"
              :key="item.id"
              class="flex items-start gap-2.5 px-4 py-3 transition-colors hover:bg-surface-muted/50"
              :class="!item.read_at && 'cursor-pointer bg-primary/5'"
              @click="onRowClick($event, item)"
              @auxclick="onItemAuxClick($event, item)"
            >
              <UIcon
                :name="item.read_at ? 'i-lucide-mail-open' : 'i-lucide-mail'"
                aria-hidden="true"
                class="mt-0.5 size-4 shrink-0"
                :class="item.read_at ? 'text-muted' : 'text-primary'"
              />
              <div class="min-w-0 flex-1 space-y-1 wrap-anywhere">
                <RouterLink
                  v-if="'href' in item && item.href"
                  :to="item.href"
                  class="block text-sm leading-snug text-default hover:underline focus-visible:outline-none focus-visible:underline"
                  :class="!item.read_at && 'font-semibold'"
                >
                  {{ item.title || titleText }}
                </RouterLink>
                <p v-else class="text-sm leading-snug text-default" :class="!item.read_at && 'font-semibold'">
                  {{ item.title || titleText }}
                </p>
                <time :datetime="item.created_at" class="block text-[0.6875rem] text-muted tabular-nums">
                  {{ formatTime(item.created_at) }}
                </time>
              </div>
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                square
                :icon="item.read_at ? 'i-lucide-mail' : 'i-lucide-check'"
                :ui="{ leadingIcon: item.read_at ? 'size-3.5' : 'size-3.5 text-primary' }"
                class="size-9 min-h-9 shrink-0 rounded-full text-muted hover:text-default"
                :disabled="busy"
                :aria-label="
                  item.read_at
                    ? pickText(locale, 'Als ungelesen markieren', 'Mark as unread')
                    : pickText(locale, 'Als gelesen markieren', 'Mark as read')
                "
                :title="
                  item.read_at
                    ? pickText(locale, 'Als ungelesen markieren', 'Mark as unread')
                    : pickText(locale, 'Als gelesen markieren', 'Mark as read')
                "
                @click="emit('markRead', item.id, !item.read_at)"
              />
            </li>
          </ul>
        </div>

        <USeparator />

        <div class="flex items-center gap-1 p-2">
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            class="flex-1 justify-center rounded-xl font-medium"
            to="/notifications"
            @click="closePopover"
          >
            {{ viewAllText }}
          </UButton>
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            square
            icon="i-lucide-settings-2"
            :ui="{ leadingIcon: 'size-4' }"
            class="size-9 min-h-9 shrink-0 rounded-xl text-muted"
            to="/settings"
            :aria-label="pickText(locale, 'Benachrichtigungseinstellungen', 'Notification settings')"
            :title="pickText(locale, 'Einstellungen', 'Settings')"
            @click="closePopover"
          />
        </div>
      </div>
    </template>
  </UPopover>
</template>
