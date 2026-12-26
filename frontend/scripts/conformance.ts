import { parse, compileTemplate } from 'vue/compiler-sfc'
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { relative, resolve, sep } from 'node:path'
const root = resolve('app')
const layers = ['atoms', 'molecules', 'organisms', 'templates']
const directTableQuery =
  /(?<!\b(?:Array|Buffer|Uint8Array|Uint16Array|Uint32Array|Int8Array|Int16Array|Int32Array|Float32Array|Float64Array|Uint8ClampedArray))\.from\s*\(/
const legacySrcImport = /['"](?:\.\.\/)+src\//
const bannedUiImport =
  /from\s+['"](?:reka-ui|lucide-vue-next|(?:~\/|\.\.\/|\.\/)+components\/ui\/|~\/composables\/useToast|\.\.\/composables\/useToast)['"]/
const MAX_SFC_LOC = 400
const SFC_LOC_RATCHET: Record<string, number> = {
  'app/components/templates/PeopleManaged.vue': 707,
  'app/components/organisms/AgendaWeek.vue': 702,
  'app/components/templates/AnnouncementAdminWorkspace.vue': 688,
  'app/components/templates/FileDetails.vue': 679,
  'app/components/templates/FinanceExpenses.vue': 677,
  'app/components/templates/SupportTicket.vue': 674,
  'app/components/templates/AgendaEvents.vue': 663,
  'app/components/templates/AgendaInvites.vue': 663,
  'app/components/templates/CompanyContracts.vue': 643,
  'app/components/templates/FileTransfer.vue': 643,
  'app/components/organisms/AdminOverviewDirectory.vue': 636,
  'app/components/templates/PermanentDeletionDialog.vue': 631,
  'app/components/templates/PeopleFeedback.vue': 589,
  'app/components/organisms/FinanceSettlementJournalCard.vue': 576,
  'app/components/molecules/CommandPalette.vue': 553,
  'app/components/organisms/ExchangePreviewDialog.vue': 549,
  'app/components/organisms/FinanceInvoiceList.vue': 543,
  'app/components/organisms/FinanceRevenueReport.vue': 536,
  'app/components/organisms/CourseStudioEditor.vue': 533,
  'app/components/templates/AccountDelivery.vue': 531,
  'app/components/templates/AcademyAccess.vue': 529,
  'app/components/templates/AdminBranding.vue': 525,
  'app/components/organisms/ApiCatalogueBrowser.vue': 524,
  'app/components/templates/CourseLtiTools.vue': 521,
  'app/components/templates/ProfileDocumentsSection.vue': 513,
  'app/components/templates/ForumWorkspace.vue': 506,
  'app/components/templates/PeopleApi.vue': 498,
  'app/components/organisms/ChatDirectoryPane.vue': 497,
  'app/components/templates/JobDirectEditDialog.vue': 486,
  'app/components/templates/PortalAuthenticatedShell.vue': 484,
  'app/components/templates/FileArchive.vue': 483,
  'app/components/organisms/ForumThreadList.vue': 472,
  'app/components/templates/FinanceWorkspace.vue': 472,
  'app/components/templates/TrainingIndicators.vue': 470,
  'app/components/organisms/WikiPageEditor.vue': 467,
  'app/components/templates/FollowupTasks.vue': 467,
  'app/components/templates/CompanyEdit.vue': 465,
  'app/components/templates/TemplateEditor.vue': 461,
  'app/components/organisms/CourseClassroom.vue': 460,
  'app/components/organisms/ExchangeEntry.vue': 460,
  'app/components/templates/JobsBoard.vue': 457,
  'app/components/templates/SupportCreate.vue': 457,
  'app/components/templates/FinanceLecturer.vue': 444,
  'app/components/organisms/JobReplacementPanel.vue': 437,
  'app/components/templates/PeopleQualifications.vue': 437,
  'app/components/templates/AdminDirectory.vue': 426,
  'app/components/templates/CourseArchive.vue': 425,
  'app/components/templates/LessonDirectory.vue': 423,
  'app/components/templates/AnnouncementsFeed.vue': 422,
  'app/components/templates/WikiWorkspace.vue': 416,
  'app/components/organisms/AgendaDetailPanel.vue': 414,
  'app/components/templates/OrdersWorkspace.vue': 411,
  'app/components/templates/GlobalSearchWorkspace.vue': 410,
  'app/components/templates/CoursesDirectory.vue': 409,
  'app/components/templates/ParticipantOverviewPanel.vue': 408,
  'app/components/templates/CourseWeightedGradebook.vue': 407,
  'app/components/templates/LearningDirectory.vue': 407,
  'app/components/templates/CourseWorkspace.vue': 405,
  'app/components/organisms/JobBoardColumn.vue': 404,
  'app/components/templates/CourseCreator.vue': 401,
}
interface TemplateAstProp {
  type: number
  name: string
  arg?: { type: number; content?: string }
}
interface TemplateAstNode {
  type: number
  tag?: string
  props?: TemplateAstProp[]
  children?: TemplateAstNode[]
  branches?: TemplateAstNode[]
  loc?: { start: { line: number } }
}
const hasTemplateProp = (node: TemplateAstNode, name: string) =>
  (node.props ?? []).some(
    (prop) =>
      (prop.type === 6 && prop.name === name) ||
      (prop.type === 7 && prop.name === 'bind' && prop.arg?.type === 4 && prop.arg.content === name),
  )
const checkFormButtons = (node: TemplateAstNode, inForm: boolean, fail: (reason: string) => void) => {
  const isForm = node.type === 1 && (node.tag === 'form' || node.tag === 'UForm' || node.tag === 'u-form')
  if (
    inForm &&
    node.type === 1 &&
    (node.tag === 'UButton' || node.tag === 'u-button') &&
    !hasTemplateProp(node, 'type') &&
    !hasTemplateProp(node, 'to') &&
    !hasTemplateProp(node, 'href')
  ) {
    const line = node.loc?.start.line ?? 0
    fail(`UButton inside form at line ${line} must specify explicit type="submit" or type="button"`)
  }
  const nextInForm = inForm || isForm
  for (const child of node.children ?? []) checkFormButtons(child, nextInForm, fail)
  for (const branch of node.branches ?? []) checkFormButtons(branch, nextInForm, fail)
}
const checkRouterScrollGuard = (routerFile: string, fail: (reason: string) => void) => {
  const source = readFileSync(routerFile, 'utf8')
  const match = /\bscrollBehavior\s*\([^)]*\)\s*\{/.exec(source)
  if (!match) {
    fail('Missing scrollBehavior handler')
    return
  }
  const bodyStart = match.index + match[0].length
  let depth = 1
  let bodyEnd = bodyStart
  while (bodyEnd < source.length && depth > 0) {
    if (source[bodyEnd] === '{') depth++
    else if (source[bodyEnd] === '}') depth--
    bodyEnd++
  }
  const body = source
    .slice(bodyStart, Math.max(bodyStart, bodyEnd - 1))
    .replace(/\/\/[^\n]*/g, '')
    .replace(/\/\*[\s\S]*?\*\//g, '')
  if (
    !/if\s*\(\s*(?:to\.path\s*===\s*from\.path|from\.path\s*===\s*to\.path)\s*\)\s*return\s+false\b/.test(
      body,
    )
  )
    fail('scrollBehavior must guard same-path query updates (if (to.path === from.path) return false)')
}
const seenRatchet = new Set<string>()
const failures: string[] = []
for (const file of readdirSync(root, { recursive: true })) {
  const fullPath = resolve(root, file)
  if (!statSync(fullPath).isFile()) continue
  if (!/\.(?:[cm]?[jt]s|[jt]sx|vue)$/.test(file)) continue
  const source = readFileSync(fullPath, 'utf8')
  const relPath = relative(process.cwd(), fullPath).split(sep).join('/')
  const fail = (reason: string) => failures.push(relPath + ' ' + reason)
  if (directTableQuery.test(source)) fail('Do not call .from() directly in frontend/app')
  if (legacySrcImport.test(source)) fail('Do not import from legacy src/')
  if (bannedUiImport.test(source)) fail('Use @nuxt/ui v4, Iconify (i-lucide-*), and #imports useToast')
  const [folder, layer] = file.split(sep)
  const component = folder === 'components'
  if (!file.endsWith('.vue')) continue
  const lineCount = source.replace(/\n$/, '').split('\n').length
  // Type checking alone can miss invalid interpolation and event expressions.
  const { descriptor, errors } = parse(source, { filename: file })
  for (const error of errors) fail(error.message)
  if (descriptor.template && !errors.length) {
    if (descriptor.template.ast)
      checkFormButtons(descriptor.template.ast as unknown as TemplateAstNode, false, fail)
    const result = compileTemplate({
      source: descriptor.template.content,
      filename: file,
      id: file,
      isProd: true,
      compilerOptions: { expressionPlugins: ['typescript'] },
    })
    for (const error of result.errors) fail(typeof error === 'string' ? error : error.message)
  }
  if (/#[\da-f]{3,8}\b|\b(?:rgb|hsl|oklch)a?\(|<style\b|\s:?[sS]tyle=/.test(source))
    fail('Use the central theme')
  if (
    /<(?:button|textarea|input|select|dialog|table|hr|details|progress|thead|tbody|tr|th|td)\b/.test(source)
  )
    fail('Use a @nuxt/ui or shared primitive')
  if (folder === 'pages' && lineCount > 25) fail('Keep Nuxt pages thin (<= 25 lines)')
  if (Object.hasOwn(SFC_LOC_RATCHET, relPath)) {
    seenRatchet.add(relPath)
    const cap = SFC_LOC_RATCHET[relPath]
    if (lineCount > cap) fail(`SFC grew beyond ratchet cap (${lineCount} > ${cap} LOC); split it`)
    else if (lineCount <= MAX_SFC_LOC)
      fail(`SFC is now <= ${MAX_SFC_LOC} LOC (${lineCount}); remove it from SFC_LOC_RATCHET`)
  } else if (lineCount > MAX_SFC_LOC) {
    fail(`SFC exceeds ${MAX_SFC_LOC} LOC (${lineCount} LOC); split it into composable + subcomponents`)
  }
  if (!component) continue
  if (!layers.includes(layer)) fail('Unknown component layer')
  if (layer !== 'templates' && /\b(?:usePortal\w*|useFetch|useRoute|useRouter|fetch)\(/.test(source))
    fail('Move data and routing out of controlled components')
  for (const match of source.matchAll(/from ['"]~\/components\/(\w+)\//g)) {
    if (layers.indexOf(match[1]) > layers.indexOf(layer)) fail('Upward dependency on ' + match[1])
  }
}
const routerOptionsPath = resolve(root, 'router.options.ts')
checkRouterScrollGuard(routerOptionsPath, (reason) => failures.push('app/router.options.ts ' + reason))
for (const entry of Object.keys(SFC_LOC_RATCHET)) {
  if (!seenRatchet.has(entry)) failures.push(`${entry} missing from disk; remove from SFC_LOC_RATCHET`)
}
if (failures.length) throw Error(failures.join('\n'))
console.log(
  'Vue component boundaries, primitives, form button types, scroll guard, thin pages, SFC ratchet and tokens checked',
)
