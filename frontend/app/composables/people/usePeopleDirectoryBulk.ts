import { computed, onBeforeUnmount, ref, shallowRef, type ComputedRef, type Ref } from 'vue'
import { usePeopleDirectoryExports } from '~/composables/people/usePeopleDirectoryExports'
import { editProfileAllowed } from '~/lib/managed-account'
import { readAccounts, type Person } from '~/lib/people-directory'
import {
  accountCompanies,
  accountRoles,
  canEditRoles,
  roleChange,
  roleNames,
  type AccountCompany,
} from '~/lib/people-management'
import { fromSelectValue, selectItem } from '~/lib/select-items'
import { abortSignalAny } from '~/lib/abort-signal'

type PeopleDirCtx = NonNullable<
  ReturnType<typeof import('~/composables/people/usePeopleDirectory').usePeopleDirectory>['ctx']['value']
>

export function usePeopleDirectoryBulk(opts: {
  actor: Ref<string>
  ctx: Ref<PeopleDirCtx | undefined>
  accounts: Ref<boolean>
  blocked: Ref<boolean>
  canDeleteAccounts: Ref<boolean>
  deletingAccount: Ref<Person | undefined>
  selectedIds: ComputedRef<readonly string[]>
  sortedRows: ComputedRef<Person[]>
  notice: Ref<string>
  noticeTone: Ref<'success' | 'info' | 'warning' | 'error'>
  bulkBusy: Ref<boolean>
  bulkNotice: Ref<string>
  bulkError: Ref<string>
  loadAllAccountsForCsv: () => Promise<{ rows: Person[]; capped: boolean }>
  bulkChangeActivation: (active: boolean) => Promise<void>
  bulkAssignRole: (role: string, mode: 'add' | 'replace', orgId: string) => Promise<void>
  toggleSelect: (id: string, checked: boolean) => void
  clearSelection: () => void
  load: (options?: { keepNotice?: boolean; keepStatus?: boolean }) => Promise<void>
  onAccountDeleted: () => void
  onSavedNotice: (msg?: string, tone?: 'success' | 'warning') => void
}) {
  const exportsState = usePeopleDirectoryExports({
    accounts: opts.accounts,
    selectedIds: opts.selectedIds,
    sortedRows: opts.sortedRows,
    bulkNotice: opts.bulkNotice,
    bulkError: opts.bulkError,
    loadAllAccountsForCsv: opts.loadAllAccountsForCsv,
  })

  const confirmBulkAction = ref<'activate' | 'deactivate' | null>(null)
  const quickEditPerson = shallowRef<Person>()
  const quickEditBusy = ref(false)
  let quickEditController: AbortController | undefined
  onBeforeUnmount(() => quickEditController?.abort())

  const deleteQueue = shallowRef<Person[]>([])
  const deleteTotal = ref(0)
  const deleteDone = ref(0)
  let advancingDelete = false
  const activeDeleteTarget = computed(() => deleteQueue.value[0] ?? opts.deletingAccount.value)

  const bulkRoleOpen = ref(false)
  const bulkRoleLoading = ref(false)
  const bulkRoleOptions = shallowRef<string[]>([])
  const bulkRoleSelected = ref('')
  const bulkRoleMode = ref<'add' | 'replace' | 'remove'>('add')
  const bulkRoleCompanies = shallowRef<AccountCompany[]>([])
  const bulkRoleOrg = ref('')
  const bulkRoleError = ref('')

  const bulkRoleItems = computed(() => [
    selectItem('Bitte auswählen', ''),
    ...bulkRoleOptions.value.map((role) => selectItem(roleNames[role] ?? role, role)),
  ])
  const bulkRoleModeItems = [
    selectItem('Rolle hinzufügen', 'add'),
    selectItem('Vorhandene Rollen ersetzen', 'replace'),
    selectItem('Einzelne Rolle entfernen', 'remove'),
  ]
  const bulkRoleOrgItems = computed(() => [
    selectItem('Bitte auswählen', ''),
    ...bulkRoleCompanies.value.map((company) => selectItem(company.name, company.id)),
  ])
  function onBulkRoleModeChange(value: unknown) {
    const next = fromSelectValue(value)
    if (next === 'add' || next === 'replace' || next === 'remove') bulkRoleMode.value = next
  }

  async function executeBulkActivation() {
    const action = confirmBulkAction.value
    confirmBulkAction.value = null
    if (!action) return
    await opts.bulkChangeActivation(action === 'activate')
  }

  function isHigherPrivilegeTarget(person: Person): boolean {
    if (!opts.ctx.value || !person.account) return false
    if (opts.ctx.value.roles.some((role) => role === 'admin' || role === 'owner')) return false
    return person.account.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')
  }

  async function openQuickEditProfile(target: Person) {
    const currentCtx = opts.ctx.value
    if (!currentCtx || !opts.actor.value || target.id === opts.actor.value || opts.blocked.value) return
    quickEditController?.abort()
    const controller = new AbortController()
    quickEditController = controller
    opts.bulkError.value = ''
    try {
      const pageData = await readAccounts(
        currentCtx.client,
        currentCtx.session,
        target.id,
        0,
        abortSignalAny([currentCtx.signal, controller.signal]),
      )
      if (controller.signal.aborted || currentCtx.signal.aborted) return
      const account = pageData.rows.find((row) => row.id === target.id)
      if (!account || !editProfileAllowed(currentCtx, account)) {
        opts.bulkError.value = 'Dieses Konto kann mit deinen aktuellen Rechten nicht bearbeitet werden.'
        return
      }
      quickEditPerson.value = account
    } catch {
      if (!controller.signal.aborted && !currentCtx.signal.aborted) {
        opts.bulkError.value = 'Kontodaten konnten nicht geladen werden.'
      }
    }
  }

  function onQuickEditSaved(message?: string) {
    quickEditPerson.value = undefined
    opts.onSavedNotice(message ?? 'Kontoprofil gespeichert.')
  }

  function startBulkDelete() {
    if (!opts.canDeleteAccounts.value || !opts.selectedIds.value.length || opts.blocked.value) return
    const idSet = new Set(opts.selectedIds.value)
    const targets = opts.sortedRows.value.filter(
      (person) => idSet.has(person.id) && person.id !== opts.actor.value && !isHigherPrivilegeTarget(person),
    )
    if (!targets.length) return
    opts.deletingAccount.value = undefined
    deleteTotal.value = targets.length
    deleteDone.value = 0
    advancingDelete = false
    deleteQueue.value = targets
  }

  function finishDeleteQueue(finished: number) {
    deleteQueue.value = []
    deleteTotal.value = 0
    deleteDone.value = 0
    opts.deletingAccount.value = undefined
    advancingDelete = false
    if (finished > 0) {
      opts.noticeTone.value = 'success'
      opts.notice.value =
        finished === 1 ? 'Account endgültig gelöscht.' : `${finished} Accounts endgültig gelöscht.`
      opts.clearSelection()
      void opts.load({ keepNotice: true })
    }
  }

  function skipDeleteQueue() {
    if (!deleteQueue.value.length) return
    advancingDelete = false
    const rest = deleteQueue.value.slice(1)
    if (!rest.length) finishDeleteQueue(deleteDone.value)
    else deleteQueue.value = rest
  }

  function onDialogDeleted() {
    if (deleteQueue.value.length) {
      const current = deleteQueue.value[0]
      advancingDelete = true
      deleteDone.value++
      if (current) opts.toggleSelect(current.id, false)
      const rest = deleteQueue.value.slice(1)
      if (!rest.length) finishDeleteQueue(deleteDone.value)
      else deleteQueue.value = rest
      return
    }
    opts.onAccountDeleted()
  }

  function onDeleteDialogOpen(open: boolean) {
    if (open) return
    if (advancingDelete) {
      advancingDelete = false
      return
    }
    if (deleteQueue.value.length) finishDeleteQueue(deleteDone.value)
    else opts.deletingAccount.value = undefined
  }

  async function openBulkRoleDialog() {
    const currentCtx = opts.ctx.value
    if (!currentCtx || !canEditRoles(currentCtx) || !opts.selectedIds.value.length || opts.blocked.value) {
      return
    }
    bulkRoleOpen.value = true
    bulkRoleError.value = ''
    bulkRoleSelected.value = ''
    bulkRoleOrg.value = ''
    bulkRoleMode.value = 'add'
    bulkRoleLoading.value = true
    try {
      const [available, companies] = await Promise.all([
        accountRoles(currentCtx),
        accountCompanies(currentCtx).catch(() => []),
      ])
      if (currentCtx.signal.aborted) return
      bulkRoleOptions.value = available
      bulkRoleCompanies.value = companies
    } catch {
      if (!currentCtx.signal.aborted) bulkRoleError.value = 'Rollenkatalog konnte nicht geladen werden.'
    } finally {
      if (!currentCtx.signal.aborted) bulkRoleLoading.value = false
    }
  }

  async function confirmBulkRole() {
    if (!bulkRoleSelected.value || opts.bulkBusy.value) return
    if (bulkRoleSelected.value === 'client' && bulkRoleMode.value !== 'remove' && !bulkRoleOrg.value) {
      bulkRoleError.value = 'Bitte ein Unternehmen für die Rolle „Unternehmen“ auswählen.'
      return
    }
    const role = bulkRoleSelected.value
    const mode = bulkRoleMode.value
    const org = bulkRoleOrg.value
    bulkRoleOpen.value = false
    if (mode === 'remove') {
      const context = opts.ctx.value
      if (!context || !opts.accounts.value || !opts.selectedIds.value.length) return
      const idSet = new Set(opts.selectedIds.value)
      const targets = opts.sortedRows.value.filter(
        (person) =>
          idSet.has(person.id) &&
          person.id !== opts.actor.value &&
          person.account &&
          person.account.can_assign_roles,
      )
      if (!targets.length) {
        opts.bulkNotice.value = ''
        opts.bulkError.value = 'Keine auswählbaren Konten für Rollenänderungen markiert.'
        return
      }
      opts.bulkBusy.value = true
      opts.bulkNotice.value = ''
      opts.bulkError.value = ''
      let succeeded = 0
      let skipped = 0
      let failed = 0
      try {
        for (const person of targets) {
          if (context.signal.aborted) return
          const currentRoles = person.account!.roles
          const nextRoles = currentRoles.filter((item) => item !== role)
          if (nextRoles.length === currentRoles.length || !nextRoles.length) {
            skipped++
            continue
          }
          try {
            await roleChange(context, person, nextRoles, '')
            succeeded++
          } catch {
            failed++
          }
        }
        if (context.signal.aborted) return
        await opts.load({ keepNotice: true, keepStatus: true })
        if (succeeded) {
          const suffix = skipped ? ` (${skipped} übersprungen)` : ''
          opts.bulkNotice.value = `Rolle für ${succeeded} Konto/Konten entfernt${suffix}.`
        } else if (skipped && !failed) {
          opts.bulkNotice.value = `${skipped} Konto/Konten unverändert (Rolle nicht vorhanden oder einzige Rolle).`
        }
        if (failed) opts.bulkError.value = `${failed} Rollenänderung(en) fehlgeschlagen.`
      } finally {
        if (!context.signal.aborted) opts.bulkBusy.value = false
      }
      return
    }
    await opts.bulkAssignRole(role, mode, org)
  }

  return {
    ...exportsState,
    confirmBulkAction,
    quickEditPerson,
    quickEditBusy,
    deleteQueue,
    deleteTotal,
    deleteDone,
    activeDeleteTarget,
    bulkRoleOpen,
    bulkRoleLoading,
    bulkRoleSelected,
    bulkRoleMode,
    bulkRoleOrg,
    bulkRoleError,
    bulkRoleItems,
    bulkRoleModeItems,
    bulkRoleOrgItems,
    onBulkRoleModeChange,
    executeBulkActivation,
    openQuickEditProfile,
    onQuickEditSaved,
    startBulkDelete,
    skipDeleteQueue,
    onDialogDeleted,
    onDeleteDialogOpen,
    openBulkRoleDialog,
    confirmBulkRole,
  }
}
