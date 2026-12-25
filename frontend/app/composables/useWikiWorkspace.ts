import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import type { LocationQueryRaw } from 'vue-router'
import { useLocale } from '~/composables/useLocale'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadCourseDocument } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import type { ForumNode } from '~/lib/forum-document'
import { sessionRequest } from '~/lib/order-request'
import { accessDenied } from '~/lib/scoped-rpc'
import {
  canEditWikiPage,
  canManageWikiLinks,
  manageWikiAttachment,
  manageWikiCourseTemplate,
  readWikiAccess,
  readWikiAttachments,
  readWikiCategories,
  readWikiCourseTemplateChoices,
  readWikiCourseTemplates,
  readWikiPage,
  readWikiPageHistory,
  readWikiPages,
  resolveLegacyWikiRedirect,
  saveWikiPage,
  type WikiAccess,
  type WikiAttachment,
  type WikiCategory,
  type WikiCourseTemplate,
  type WikiCourseTemplateChoice,
  type WikiLocale,
  type WikiPageDetail,
  type WikiPageSummary,
  type WikiRequest,
  type WikiRevision,
  type WikiStatus,
} from '~/lib/wiki'
import { safeRandomUuid } from '~/lib/random-uuid'

export type WikiStatusFilter = 'all' | WikiStatus
export type WikiWorkspaceState = 'loading' | 'ready' | 'unavailable' | 'denied'

export function useWikiWorkspace() {
  const client = usePortal()
  const route = useRoute()
  const router = useRouter()
  const config = useRuntimeConfig().public
  const { session, authenticated, permissions } = usePortalAuth()
  const { locale: appLocale } = useLocale()

  const redirecting = ref(false)
  const state = ref<WikiWorkspaceState>('loading')
  const detailLoading = ref(false)
  const detailError = ref('')
  const historyOpen = ref(false)
  const historyLoading = ref(false)
  const historyError = ref('')
  const busy = ref(false)
  const uploading = ref(false)
  const actionError = ref('')
  const actionSuccess = ref('')

  const access = shallowRef<WikiAccess>()
  const categories = shallowRef<WikiCategory[]>([])
  const pages = shallowRef<WikiPageSummary[]>([])
  const selectedPage = shallowRef<WikiPageDetail>()
  const attachments = shallowRef<WikiAttachment[]>([])
  const templates = shallowRef<WikiCourseTemplate[]>([])
  const templateChoices = shallowRef<WikiCourseTemplateChoice[]>([])
  const history = shallowRef<WikiRevision[]>([])

  const search = ref('')
  const categoryFilter = ref('')
  const localeFilter = ref<WikiLocale | ''>('')
  const statusFilter = ref<WikiStatusFilter>('all')
  const includeArchived = ref(false)

  const editorOpen = ref(false)
  const editorMode = ref<'create' | 'edit'>('create')
  const canDeletePages = ref(false)
  const deleteDialogOpen = ref(false)

  const retryTick = ref(0)
  let listAbort: AbortController | undefined
  let detailAbort: AbortController | undefined
  let historyAbort: AbortController | undefined
  let actionAbort = new AbortController()
  let deleteCheckedFor: string | undefined

  function abortAll() {
    listAbort?.abort()
    detailAbort?.abort()
    historyAbort?.abort()
    actionAbort.abort()
    actionAbort = new AbortController()
  }

  onScopeDispose(abortAll)

  const queryText = (name: string): string => {
    const raw = route.query[name]
    const value = Array.isArray(raw) ? raw[0] : raw
    return typeof value === 'string' ? value : ''
  }

  const selectedId = computed(() => queryText('page'))
  const actorId = computed(() => session.value?.user.id)
  const canPublish = computed(() => Boolean(access.value?.can_publish_wiki))
  const activeCategories = computed(() => categories.value.filter((item) => !item.archived))

  const filteredPages = computed(() => {
    if (statusFilter.value === 'all') return pages.value
    return pages.value.filter((item) => item.status === statusFilter.value)
  })

  const canEditSelected = computed(() =>
    selectedPage.value ? canEditWikiPage(access.value, actorId.value, selectedPage.value) : false,
  )

  const canManageSelectedLinks = computed(() =>
    selectedPage.value ? canManageWikiLinks(access.value, actorId.value, selectedPage.value) : false,
  )

  const deleteCtx = computed<DeletionContext | undefined>(() =>
    client && session.value ? { client, session: session.value, signal: actionAbort.signal } : undefined,
  )

  function createRequest(signal: AbortSignal): WikiRequest | undefined {
    const active = session.value
    if (!client || !authenticated.value || !active) return undefined
    return (name, args = {}) => sessionRequest(client, active, name, args, signal)
  }

  function resetState() {
    abortAll()
    access.value = undefined
    categories.value = []
    pages.value = []
    selectedPage.value = undefined
    attachments.value = []
    templates.value = []
    templateChoices.value = []
    history.value = []
    historyOpen.value = false
    historyError.value = ''
    detailError.value = ''
    actionError.value = ''
    actionSuccess.value = ''
    editorOpen.value = false
    deleteDialogOpen.value = false
    canDeletePages.value = false
    deleteCheckedFor = undefined
  }

  function maybeCheckDeleteAccess() {
    const ctx = deleteCtx.value
    const id = actorId.value
    if (!ctx || !id || !canPublish.value || deleteCheckedFor === id) return
    deleteCheckedFor = id
    void deletionAccess(ctx)
      .then((result) => {
        if (!ctx.signal.aborted) {
          canDeletePages.value = result.can_admin && result.kinds.includes('wiki_page')
        }
      })
      .catch(() => {
        if (!ctx.signal.aborted) canDeletePages.value = false
      })
  }

  function clearFeedback() {
    actionError.value = ''
    actionSuccess.value = ''
  }

  function updateQuery(patch: LocationQueryRaw) {
    const next: LocationQueryRaw = { ...route.query, ...patch }
    for (const [key, value] of Object.entries(next)) {
      if (value === undefined || value === null || value === '') delete next[key]
    }
    void router.push({ query: next })
  }

  function applyFilters() {
    updateQuery({
      q: search.value.trim() || undefined,
      category: categoryFilter.value || undefined,
      locale: localeFilter.value || undefined,
      archived: canPublish.value && includeArchived.value ? '1' : undefined,
    })
  }

  function toggleArchived() {
    if (!canPublish.value) return
    includeArchived.value = !includeArchived.value
    if (!includeArchived.value && statusFilter.value === 'archived') statusFilter.value = 'all'
    applyFilters()
  }

  function selectPage(id: string) {
    clearFeedback()
    editorOpen.value = false
    historyOpen.value = false
    updateQuery({ page: id })
  }

  function clearSelection() {
    clearFeedback()
    editorOpen.value = false
    historyOpen.value = false
    updateQuery({ page: undefined })
  }

  function openCreateEditor() {
    if (!access.value?.can_author) return
    clearFeedback()
    editorMode.value = 'create'
    editorOpen.value = true
  }

  function openEditEditor() {
    if (!selectedPage.value || !canEditSelected.value) return
    clearFeedback()
    editorMode.value = 'edit'
    editorOpen.value = true
  }

  function closeEditor() {
    editorOpen.value = false
    actionError.value = ''
  }

  async function loadWorkspace(prevIdentity: string | undefined, currentIdentity: string) {
    listAbort?.abort()
    const ctrl = new AbortController()
    listAbort = ctrl
    const sameIdentity = prevIdentity === currentIdentity
    if (!sameIdentity) resetState()
    if (!session.value || !authenticated.value || !client) {
      resetState()
      state.value = 'denied'
      return
    }
    const request = createRequest(ctrl.signal)
    if (!request || !actorId.value) {
      state.value = 'denied'
      return
    }
    if (!access.value) state.value = 'loading'
    search.value = queryText('q')
    categoryFilter.value = queryText('category')
    const rawLocale = queryText('locale')
    localeFilter.value = rawLocale === 'de' || rawLocale === 'en' ? rawLocale : ''
    includeArchived.value = queryText('archived') === '1'
    try {
      const loadedAccess = await readWikiAccess(request, actorId.value, {
        cache: true,
        signal: ctrl.signal,
      })
      if (ctrl.signal.aborted) return
      access.value = loadedAccess
      const showArchived = loadedAccess.can_publish_wiki && includeArchived.value
      const [loadedCategories, loadedPages] = await Promise.all([
        readWikiCategories(request, actorId.value, { cache: true, signal: ctrl.signal }),
        readWikiPages(request, {
          search: search.value,
          locale: localeFilter.value,
          categoryId: categoryFilter.value || undefined,
          includeArchived: showArchived,
        }),
      ])
      if (ctrl.signal.aborted) return
      categories.value = loadedCategories
      pages.value = loadedPages
      state.value = 'ready'
      if (loadedAccess.can_publish_wiki) maybeCheckDeleteAccess()
    } catch (reason) {
      if (ctrl.signal.aborted) return
      if (accessDenied(reason)) {
        resetState()
        state.value = 'denied'
      } else {
        state.value = 'unavailable'
        if (pages.value.length) {
          actionError.value = 'Aktualisierung fehlgeschlagen. Angezeigter Stand kann veraltet sein.'
        }
      }
    }
  }

  async function loadPageDetail(pageId: string) {
    detailAbort?.abort()
    historyAbort?.abort()
    detailError.value = ''
    historyOpen.value = false
    history.value = []
    historyError.value = ''
    if (!pageId) {
      selectedPage.value = undefined
      attachments.value = []
      templates.value = []
      templateChoices.value = []
      detailLoading.value = false
      return
    }
    const ctrl = new AbortController()
    detailAbort = ctrl
    const request = createRequest(ctrl.signal)
    if (!request || !access.value?.can_author) return
    detailLoading.value = true
    try {
      const [page, loadedAttachments, loadedTemplates] = await Promise.all([
        readWikiPage(request, pageId),
        readWikiAttachments(request, pageId),
        readWikiCourseTemplates(request, pageId),
      ])
      if (ctrl.signal.aborted) return
      selectedPage.value = page
      attachments.value = loadedAttachments
      templates.value = loadedTemplates
      if (canManageWikiLinks(access.value, actorId.value, page)) {
        const choices = await readWikiCourseTemplateChoices(request, pageId, null)
        if (!ctrl.signal.aborted) templateChoices.value = choices
      } else {
        templateChoices.value = []
      }
    } catch (reason) {
      if (ctrl.signal.aborted) return
      selectedPage.value = undefined
      attachments.value = []
      templates.value = []
      templateChoices.value = []
      detailError.value = accessDenied(reason)
        ? 'Auf diese Wikiseite besteht kein Zugriff.'
        : 'Die Wikiseite konnte nicht geladen werden.'
    } finally {
      if (!ctrl.signal.aborted) detailLoading.value = false
    }
  }

  async function openHistory() {
    const current = selectedPage.value
    if (!current) return
    historyAbort?.abort()
    const ctrl = new AbortController()
    historyAbort = ctrl
    const request = createRequest(ctrl.signal)
    if (!request) return
    historyOpen.value = true
    historyLoading.value = true
    historyError.value = ''
    try {
      const rows = await readWikiPageHistory(request, current.id)
      if (!ctrl.signal.aborted) history.value = rows
    } catch (reason) {
      if (!ctrl.signal.aborted) {
        historyError.value = accessDenied(reason)
          ? 'Kein Zugriff auf die Versionshistorie.'
          : 'Versionshistorie konnte nicht geladen werden.'
      }
    } finally {
      if (!ctrl.signal.aborted) historyLoading.value = false
    }
  }

  function mapWriteError(reason: unknown, fallback: string): string {
    if (reason instanceof Error) {
      if (reason.message === 'wiki_title') return 'Bitte gib einen Titel zwischen 1 und 200 Zeichen ein.'
      if (reason.message === 'wiki_content')
        return 'Für die Veröffentlichung wird Inhalt benötigt (ohne Nullzeichen).'
      if (reason.message === 'wiki_size') return 'Der Inhalt überschreitet das Limit von 200 KB.'
    }
    if (accessDenied(reason)) return 'Keine Berechtigung für diese Aktion.'
    const status =
      typeof reason === 'object' && reason !== null && 'status' in reason ? reason.status : undefined
    if (status === 409)
      return 'Die Seite wurde inzwischen geändert. Bitte aktualisiere sie und versuche es erneut.'
    return fallback
  }

  async function saveEditor(payload: {
    title: string
    locale: WikiLocale
    categoryId: string
    content: ForumNode
    status: WikiStatus
  }) {
    const currentAccess = access.value
    const request = createRequest(actionAbort.signal)
    if (!request || !currentAccess || busy.value) return
    busy.value = true
    clearFeedback()
    try {
      const editing = editorMode.value === 'edit' ? selectedPage.value : undefined
      const result = await saveWikiPage(request, currentAccess, {
        id: editing?.id ?? null,
        expectedVersion: editing?.version ?? null,
        ...payload,
      })
      if (actionAbort.signal.aborted) return
      actionSuccess.value =
        payload.status === 'published'
          ? 'Wikiseite veröffentlicht.'
          : payload.status === 'archived'
            ? 'Wikiseite archiviert.'
            : 'Entwurf gespeichert.'
      editorOpen.value = false
      retryTick.value++
      if (result.page_id !== selectedId.value) {
        updateQuery({ page: result.page_id })
      } else {
        await loadPageDetail(result.page_id)
      }
    } catch (reason) {
      if (!actionAbort.signal.aborted) {
        actionError.value = mapWriteError(reason, 'Speichern fehlgeschlagen. Bitte Eingaben prüfen.')
      }
    } finally {
      if (!actionAbort.signal.aborted) busy.value = false
    }
  }

  async function quickStatusSave(status: WikiStatus, successText: string) {
    const page = selectedPage.value
    const currentAccess = access.value
    const request = createRequest(actionAbort.signal)
    if (!page || !currentAccess || !request || busy.value) return
    busy.value = true
    clearFeedback()
    try {
      await saveWikiPage(request, currentAccess, {
        id: page.id,
        expectedVersion: page.version,
        title: page.title,
        locale: page.locale,
        categoryId: page.category_id,
        content: page.content,
        status,
      })
      if (actionAbort.signal.aborted) return
      actionSuccess.value = successText
      retryTick.value++
      await loadPageDetail(page.id)
    } catch (reason) {
      if (!actionAbort.signal.aborted) {
        actionError.value = mapWriteError(reason, 'Status konnte nicht geändert werden.')
      }
    } finally {
      if (!actionAbort.signal.aborted) busy.value = false
    }
  }

  async function uploadAttachment(file: File) {
    const page = selectedPage.value
    const active = session.value
    const request = createRequest(actionAbort.signal)
    if (!page || !active || !client || !request || !canManageSelectedLinks.value || uploading.value) return
    uploading.value = true
    clearFeedback()
    try {
      const uploaded = await uploadDocument(
        client,
        active,
        config,
        { scope: 'personal', kind: 'material' },
        file,
        safeRandomUuid(),
        actionAbort.signal,
      )
      await manageWikiAttachment(request, {
        pageId: page.id,
        revision: page.version,
        versionId: uploaded.current_version_id,
        remove: false,
      })
      if (actionAbort.signal.aborted) return
      actionSuccess.value = 'Anhang hinzugefügt.'
      await loadPageDetail(page.id)
    } catch (reason) {
      if (!actionAbort.signal.aborted) {
        actionError.value =
          reason instanceof Error &&
          /^(file_size|file_type|scan_rejected|scanner_unavailable|HTTP )/.test(reason.message)
            ? uploadFailure(reason)
            : mapWriteError(reason, 'Anhang konnte nicht verknüpft werden.')
      }
    } finally {
      if (!actionAbort.signal.aborted) uploading.value = false
    }
  }

  async function removeAttachment(attachment: WikiAttachment) {
    const page = selectedPage.value
    const request = createRequest(actionAbort.signal)
    if (!page || !request || !canManageSelectedLinks.value || busy.value) return
    busy.value = true
    clearFeedback()
    try {
      await manageWikiAttachment(request, {
        pageId: page.id,
        revision: page.version,
        versionId: attachment.version_id,
        remove: true,
      })
      if (actionAbort.signal.aborted) return
      actionSuccess.value = 'Anhang entfernt.'
      await loadPageDetail(page.id)
    } catch (reason) {
      if (!actionAbort.signal.aborted) {
        actionError.value = mapWriteError(reason, 'Anhang konnte nicht entfernt werden.')
      }
    } finally {
      if (!actionAbort.signal.aborted) busy.value = false
    }
  }

  async function downloadAttachment(attachment: WikiAttachment) {
    const active = session.value
    if (!client || !active) return
    clearFeedback()
    try {
      await downloadCourseDocument({
        client,
        session: active,
        config,
        signal: actionAbort.signal,
        name: attachment.name,
        courseDocument: { kind: 'wiki_resource', id: attachment.id },
      })
    } catch (reason) {
      if (!actionAbort.signal.aborted) {
        actionError.value = accessDenied(reason)
          ? 'Keine Berechtigung zum Herunterladen dieses Anhangs.'
          : 'Der Anhang konnte nicht heruntergeladen werden.'
      }
    }
  }

  async function linkTemplate(templateId: string) {
    const page = selectedPage.value
    const request = createRequest(actionAbort.signal)
    if (!page || !request || !canManageSelectedLinks.value || !templateId || busy.value) return
    busy.value = true
    clearFeedback()
    try {
      await manageWikiCourseTemplate(request, {
        pageId: page.id,
        revision: page.version,
        templateId,
        remove: false,
        organisationId: null,
      })
      if (actionAbort.signal.aborted) return
      actionSuccess.value = 'Kursvorlage verknüpft.'
      await loadPageDetail(page.id)
    } catch (reason) {
      if (!actionAbort.signal.aborted) {
        actionError.value = mapWriteError(reason, 'Kursvorlage konnte nicht verknüpft werden.')
      }
    } finally {
      if (!actionAbort.signal.aborted) busy.value = false
    }
  }

  async function unlinkTemplate(templateId: string) {
    const page = selectedPage.value
    const request = createRequest(actionAbort.signal)
    if (!page || !request || !canManageSelectedLinks.value || busy.value) return
    busy.value = true
    clearFeedback()
    try {
      await manageWikiCourseTemplate(request, {
        pageId: page.id,
        revision: page.version,
        templateId,
        remove: true,
        organisationId: null,
      })
      if (actionAbort.signal.aborted) return
      actionSuccess.value = 'Verknüpfung zur Kursvorlage entfernt.'
      await loadPageDetail(page.id)
    } catch (reason) {
      if (!actionAbort.signal.aborted) {
        actionError.value = mapWriteError(reason, 'Verknüpfung konnte nicht entfernt werden.')
      }
    } finally {
      if (!actionAbort.signal.aborted) busy.value = false
    }
  }

  function requestDeletePage() {
    if (selectedPage.value && canDeletePages.value) deleteDialogOpen.value = true
  }

  function onPageDeleted() {
    deleteDialogOpen.value = false
    actionSuccess.value = 'Wikiseite endgültig gelöscht.'
    retryTick.value++
    updateQuery({ page: undefined })
  }

  let previousIdentity: string | undefined
  watch(
    [
      () => session.value?.user.id,
      authenticated,
      () => JSON.stringify(permissions.value),
      () => queryText('section'),
      () => queryText('q'),
      () => queryText('category'),
      () => queryText('locale'),
      () => queryText('archived'),
      retryTick,
    ],
    () => {
      const legacy = resolveLegacyWikiRedirect(route.query, route.hash)
      if (legacy) {
        redirecting.value = true
        void router.replace(legacy)
        return
      }
      redirecting.value = false
      const identity = `${session.value?.user.id ?? ''}|${authenticated.value}|${JSON.stringify(permissions.value)}`
      void loadWorkspace(previousIdentity, identity)
      previousIdentity = identity
    },
    { immediate: true, flush: 'sync' },
  )

  watch(
    [selectedId, () => access.value?.can_author, () => session.value?.user.id],
    ([pageId, authorized]) => {
      if (redirecting.value || !authorized) return
      void loadPageDetail(pageId)
    },
    { immediate: true },
  )

  return {
    redirecting,
    state,
    detailLoading,
    detailError,
    historyOpen,
    historyLoading,
    historyError,
    busy,
    uploading,
    actionError,
    actionSuccess,
    access,
    appLocale,
    categories,
    activeCategories,
    pages,
    filteredPages,
    selectedId,
    selectedPage,
    attachments,
    templates,
    templateChoices,
    history,
    search,
    categoryFilter,
    localeFilter,
    statusFilter,
    includeArchived,
    editorOpen,
    editorMode,
    canPublish,
    canEditSelected,
    canManageSelectedLinks,
    canDeletePages,
    deleteDialogOpen,
    deleteCtx,
    retry: () => retryTick.value++,
    applyFilters,
    toggleArchived,
    selectPage,
    clearSelection,
    openCreateEditor,
    openEditEditor,
    closeEditor,
    openHistory,
    saveEditor,
    publishSelected: () => quickStatusSave('published', 'Wikiseite veröffentlicht.'),
    archiveSelected: () => quickStatusSave('archived', 'Wikiseite archiviert.'),
    restoreSelected: () => quickStatusSave('draft', 'Entwurf zum Wiederherstellen erstellt.'),
    uploadAttachment,
    removeAttachment,
    downloadAttachment,
    linkTemplate,
    unlinkTemplate,
    requestDeletePage,
    onPageDeleted,
  }
}
