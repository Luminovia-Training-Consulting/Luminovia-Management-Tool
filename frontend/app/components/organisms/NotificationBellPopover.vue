<script setup lang="ts">
import { Bell, Check, CheckCheck, Clock, Mail, MailOpen, Settings2 } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Popover from '~/components/ui/Popover.vue'
import Separator from '~/components/ui/Separator.vue'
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

function onItemLinkClick(event: MouseEvent, item: NotificationItem) {
  if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return
  if (!item.read_at) emit('markRead', item.id, true)
  open.value = false
}

function closePopover() {
  open.value = false
}
</script>

<template>
  <Popover
    :open="open"
    align="end"
    class="w-[min(23rem,calc(100vw-2rem))] overflow-hidden rounded-2xl p-0"
    @update:open="onOpenChange"
  >
    <template #trigger>
      <Button
        type="button"
        variant="tinted"
        size="icon"
        class="relative rounded-xl [&_svg]:size-5"
        :aria-label="label"
        :title="label"
      >
        <Bell aria-hidden="true" />
        <span
          v-if="unreadCount > 0"
          aria-hidden="true"
          class="absolute -end-1 -top-1 grid h-4.5 min-w-4.5 place-items-center rounded-full bg-destructive px-1 text-[0.625rem] font-semibold leading-none text-destructive-foreground ring-2 ring-surface tabular-nums"
        >
          {{ unreadCount > 99 ? '99+' : unreadCount }}
        </span>
      </Button>
    </template>

    <div v-if="open" class="grid">
      <div class="grid gap-2.5 bg-surface-muted/40 px-4 py-3">
        <div class="flex items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-2">
            <h2 class="truncate font-display text-sm font-semibold text-foreground">{{ titleText }}</h2>
            <Badge v-if="unreadCount > 0" variant="default" class="tabular-nums">
              {{ unreadCount > 99 ? '99+' : unreadCount }}
            </Badge>
          </div>
          <Button
            v-if="unreadCount > 0"
            type="button"
            variant="ghost"
            size="sm"
            shape="pill"
            class="h-7 shrink-0 gap-1 px-2 text-xs"
            :disabled="busy"
            @click="emit('markAllRead')"
          >
            <CheckCheck class="size-3.5" aria-hidden="true" />
            {{ markAllText }}
          </Button>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-1" role="group" :aria-label="titleText">
            <Button
              type="button"
              size="sm"
              shape="pill"
              :variant="!unreadOnly ? 'tinted' : 'ghost'"
              class="h-7 px-2.5 text-xs"
              :aria-pressed="!unreadOnly"
              :disabled="loading"
              @click="unreadOnly && emit('toggleUnread')"
            >
              {{ allText }}
            </Button>
            <Button
              type="button"
              size="sm"
              shape="pill"
              :variant="unreadOnly ? 'tinted' : 'ghost'"
              class="h-7 px-2.5 text-xs"
              :aria-pressed="unreadOnly"
              :disabled="loading"
              @click="!unreadOnly && emit('toggleUnread')"
            >
              {{ unreadText }}
            </Button>
          </div>
          <Badge v-if="quietActive" variant="warning" class="gap-1 text-[0.6875rem]">
            <Clock class="size-3" aria-hidden="true" />
            {{ quietText }}
          </Badge>
        </div>
      </div>

      <Separator />

      <div class="max-h-80 overflow-y-auto overscroll-contain">
        <p
          v-if="loading && !items.length"
          role="status"
          class="px-4 py-6 text-center text-xs text-muted-foreground"
        >
          {{ loadingText }}
        </p>
        <p v-else-if="!items.length" class="px-4 py-6 text-center text-xs text-muted-foreground">
          {{ emptyText }}
        </p>
        <ul v-else class="divide-y divide-hairline/70">
          <li
            v-for="item in items"
            :key="item.id"
            class="flex items-start gap-2.5 px-4 py-3 transition-colors hover:bg-surface-muted/50"
            :class="!item.read_at && 'bg-primary/5'"
          >
            <component
              :is="item.read_at ? MailOpen : Mail"
              aria-hidden="true"
              class="mt-0.5 size-4 shrink-0"
              :class="item.read_at ? 'text-muted-foreground' : 'text-primary'"
            />
            <div class="min-w-0 flex-1 space-y-1 wrap-anywhere">
              <RouterLink
                v-if="'href' in item && item.href"
                :to="item.href"
                class="block text-sm leading-snug text-foreground hover:underline focus-visible:outline-none focus-visible:underline"
                :class="!item.read_at && 'font-semibold'"
                @click="onItemLinkClick($event, item)"
              >
                {{ item.title || titleText }}
              </RouterLink>
              <p
                v-else
                class="text-sm leading-snug text-foreground"
                :class="!item.read_at && 'font-semibold'"
              >
                {{ item.title || titleText }}
              </p>
              <time
                :datetime="item.created_at"
                class="block text-[0.6875rem] text-muted-foreground tabular-nums"
              >
                {{ formatTime(item.created_at) }}
              </time>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              shape="pill"
              class="shrink-0 text-muted-foreground hover:text-foreground"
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
            >
              <Check v-if="!item.read_at" class="size-3.5 text-primary" aria-hidden="true" />
              <Mail v-else class="size-3.5" aria-hidden="true" />
            </Button>
          </li>
        </ul>
      </div>

      <Separator />

      <div class="flex items-center gap-1 p-2">
        <Button as-child variant="ghost" size="sm" class="flex-1 justify-center rounded-xl font-medium">
          <RouterLink to="/notifications" @click="closePopover">{{ viewAllText }}</RouterLink>
        </Button>
        <Button as-child variant="ghost" size="icon-sm" class="shrink-0 rounded-xl text-muted-foreground">
          <RouterLink
            to="/settings"
            :aria-label="pickText(locale, 'Benachrichtigungseinstellungen', 'Notification settings')"
            :title="pickText(locale, 'Einstellungen', 'Settings')"
            @click="closePopover"
          >
            <Settings2 class="size-4" aria-hidden="true" />
          </RouterLink>
        </Button>
      </div>
    </div>
  </Popover>
</template>
