import { describe, expect, expectTypeOf, it } from 'vitest'
import type {
  CourseJsonExportInput,
  DashboardFinancialSummaryRow,
  JsonValue,
  NativeRpcName,
  NativeRpcRequestMap,
  NativeRpcResponseMap,
  PortalAccessInput,
  SaveMailConfigurationInput,
  SetCompanyLecturerBlockInput,
  SupportInboxInput,
  TaxonomyCatalogueInput,
  UpdateSupportTicketInput,
  WorkTaskRecord,
  WorkTasksPageInput,
  WorkTasksResponse,
} from '../shared/generated/rust'
import type { InstallationCapabilities } from '../shared/generated/rust/portal'
import { parseInstallation } from '../app/lib/installation'
import { mailPayload, type MailConfig, type MailDraft } from '../app/lib/admin-mail'
import { courseRequest } from '../app/lib/course-library'
import { expenseQuery } from '../app/lib/finance-expenses'
import { enquiryInput } from '../app/lib/enquiry-desk'
import type {
  NativeRpcArgs,
  NativeRpcResponseMap as ScopedRpcResponseMap,
  NativeRpcResult,
  ScopedRpc,
  ScopedRpcArgTuple,
} from '../app/lib/scoped-rpc'

describe('generated ts-rs 12.0.1 Rust contracts', () => {
  it('aligns NativeRpcRequestMap and empty-struct normalization with scopedRpc', () => {
    expectTypeOf<NativeRpcName>().toEqualTypeOf<keyof NativeRpcRequestMap>()
    expectTypeOf<ScopedRpcResponseMap>().toEqualTypeOf<NativeRpcResponseMap>()
    expectTypeOf<keyof NativeRpcResponseMap>().toEqualTypeOf<NativeRpcName>()
    expectTypeOf<NativeRpcResult<'unknown_postgrest_rpc'>>().toEqualTypeOf<unknown>()
    expectTypeOf<NativeRpcResult<'work_tasks'>>().toEqualTypeOf<NativeRpcResponseMap['work_tasks']>()
    expectTypeOf<NativeRpcResult<'work_tasks'>>().toEqualTypeOf<WorkTasksResponse>()
    expectTypeOf<WorkTasksResponse['items']>().toEqualTypeOf<WorkTaskRecord[]>()
    expectTypeOf<WorkTaskRecord>().toMatchTypeOf<{
      id: string
      title: string
      assignee_id: string
      assignee_name: string | null
      source_room_id: string | null
      version: number
    }>()
    type ExpectedScopedRpc = <R extends string>(
      method: R,
      ...args: ScopedRpcArgTuple<R>
    ) => Promise<NativeRpcResult<R>>
    expectTypeOf<ScopedRpc>().toEqualTypeOf<ExpectedScopedRpc>()
    expectTypeOf<ScopedRpcArgTuple<'work_tasks'>>().toEqualTypeOf<[args: WorkTasksPageInput]>()
    expectTypeOf<NativeRpcArgs<'support_context'>>().toEqualTypeOf<Record<string, never>>()
    expectTypeOf<ScopedRpcArgTuple<'support_context'>>().toEqualTypeOf<[args?: Record<string, never>]>()
    expectTypeOf<NativeRpcArgs<'portal_access'>>().toEqualTypeOf<PortalAccessInput>()
    expectTypeOf<ScopedRpcArgTuple<'portal_access'>>().toEqualTypeOf<[args?: PortalAccessInput]>()
    expectTypeOf<ScopedRpcArgTuple<'support_inbox'>>().toEqualTypeOf<[args: SupportInboxInput]>()
    expectTypeOf<ScopedRpcArgTuple<'unknown_postgrest_rpc'>>().toEqualTypeOf<
      [args?: Record<string, unknown>]
    >()
    expectTypeOf<NativeRpcRequestMap['update_support_ticket']>().toEqualTypeOf<UpdateSupportTicketInput>()
    expectTypeOf<NativeRpcRequestMap['course_json_export']>().toEqualTypeOf<CourseJsonExportInput>()
    expectTypeOf<
      NativeRpcRequestMap['set_company_lecturer_block']
    >().toEqualTypeOf<SetCompanyLecturerBlockInput>()
    expectTypeOf<NativeRpcRequestMap['taxonomy_catalogue']>().toEqualTypeOf<TaxonomyCatalogueInput>()
    expectTypeOf<NativeRpcRequestMap['save_mail_configuration']>().toEqualTypeOf<SaveMailConfigurationInput>()
    expectTypeOf<DashboardFinancialSummaryRow['kind']>().toEqualTypeOf<'platform' | 'client' | 'lecturer'>()
  })

  it('parses Rust InstallationCapabilities payloads consistently in both editions', () => {
    const internalCapabilities = {
      installation_id: 'internal-portal',
      edition: 'internal',
      licence_status: 'active',
      customer_ready: true,
      lms_available: true,
      marketplace_available: true,
      company_premium_switch_available: true,
    } satisfies InstallationCapabilities

    expect(
      parseInstallation(
        { installationId: 'internal-portal', installationEdition: 'internal' },
        internalCapabilities,
      ),
    ).toEqual({
      edition: 'internal',
      academy: false,
      writable: true,
      lms: true,
    })

    const academyCapabilities = {
      installation_id: 'academy-example',
      edition: 'customer-managed',
      licence_status: 'grace',
      customer_ready: true,
      lms_available: false,
      marketplace_available: false,
      company_premium_switch_available: false,
      academy_standard_only: true,
    } satisfies InstallationCapabilities

    expect(
      parseInstallation(
        { installationId: 'academy-example', installationEdition: 'customer-managed' },
        academyCapabilities,
      ),
    ).toEqual({
      edition: 'customer-managed',
      academy: true,
      writable: false,
      lms: false,
    })
  })

  it('keeps domain builders aligned with generated Rust input contracts', () => {
    const actor = '00000000-0000-4000-8000-000000000001'
    const runId = '00000000-0000-4000-8000-000000000002'
    const req = courseRequest(actor, runId, true) satisfies NativeRpcArgs<'course_library'>
    expect(req).toEqual({
      p_lookup: 'runs',
      actor,
      company: null,
      run: runId,
      before_at: null,
      before_id: null,
      metadata: true,
      assignments: true,
      own: false,
      internal: false,
    })

    const query = expenseQuery('personal', {
      p_from: '2026-01-01',
      p_through: '2026-01-31',
      p_state: 'submitted',
      p_currency: 'EUR',
      p_assignment: '',
      p_lecturer: '',
      p_customer: '',
      p_course: '',
    }) satisfies NativeRpcArgs<'lecturer_expense_report'>
    expect(query).toEqual({
      p_staff: false,
      p_from: '2026-01-01',
      p_through: '2026-01-31',
      p_state: 'submitted',
      p_currency: 'EUR',
      p_assignment: null,
      p_lecturer: null,
      p_customer: null,
      p_course: null,
    })

    const mailConfig: MailConfig = {
      version: 3,
      smtp: {
        enabled: false,
        host: null,
        port: null,
        security: null,
        credentials_configured: false,
        last_test: null,
      },
      imap: {
        enabled: false,
        host: null,
        port: null,
        security: null,
        credentials_configured: false,
        last_test: null,
      },
    }
    const mailDraft: MailDraft = {
      smtp: {
        enabled: false,
        host: '',
        port: '465',
        security: 'implicit_tls',
        sender_email: '',
        sender_name: '',
        username: '',
        password: '',
      },
      imap: {
        enabled: false,
        host: '',
        port: '993',
        security: 'implicit_tls',
        sender_email: '',
        sender_name: '',
        username: '',
        password: '',
      },
    }
    const payload = mailPayload(mailConfig, mailDraft, true) satisfies SaveMailConfigurationInput
    expect(payload).toEqual({
      p_expected_version: 3,
      p_smtp: { enabled: false },
      p_imap: { enabled: false },
    })

    const jsonPayload = {
      p_ticket_id: runId,
      p_expected_version: 2,
      p_request_id: actor,
      p_action: 'reply',
      p_payload: { body: 'Checked' } satisfies JsonValue,
    } satisfies UpdateSupportTicketInput
    expect(jsonPayload.p_action).toBe('reply')

    const exportArgs = {
      p_template_id: null,
      p_run_id: runId,
      p_job_id: null,
      p_include_budget: false,
      p_include_materials: true,
      p_include_assignee: false,
    } satisfies CourseJsonExportInput
    expect(exportArgs.p_run_id).toBe(runId)

    const blockArgs = {
      p_organisation_id: actor,
      p_lecturer_id: runId,
      p_blocked: true,
      p_expected_version: 0,
    } satisfies SetCompanyLecturerBlockInput
    expect(blockArgs.p_blocked).toBe(true)

    const notePayload = enquiryInput(
      {
        id: runId,
        version: 1,
        status: 'received',
        responsible_id: null,
        organisation_id: null,
        course_run_id: null,
        received_at: '2026-01-01T10:00:00+01:00',
        updated_at: '2026-01-01T10:00:00+01:00',
        payload: {
          company_name: 'Example Co',
          contact_name: 'Alex Example',
          email: 'alex@example.test',
          phone: '',
          topic: 'TypeScript',
          message: 'Hello',
          preferred_dates: '',
          duration: '',
          delivery_type: 'online',
          time_zone: 'Europe/Berlin',
          locale: 'en',
          privacy_notice_version: '1',
          consent: true,
        },
        history: [],
      },
      { staff: [], organisations: [], templates: [], can_convert: false },
      false,
      { action: 'note', value: '', note: 'Reviewed' },
    )
    expectTypeOf(notePayload).toEqualTypeOf<{ [key: string]: JsonValue } | null>()
    expect(notePayload).toEqual({ note: 'Reviewed' })

    const taxonomy = {
      p_search: null,
      p_kind: 'topic',
      p_include_archived: false,
    } satisfies TaxonomyCatalogueInput
    expect(taxonomy.p_include_archived).toBe(false)
  })

  it('covers every literal frontend .rpc and wrapper RPC name in NativeRpcRequestMap', async () => {
    const { readdir, readFile } = await import('node:fs/promises')
    const { join } = await import('node:path')
    const root = new URL('..', import.meta.url).pathname
    const rpcMapSource = await readFile(join(root, 'shared/generated/rust/rpc-map.ts'), 'utf8')
    const known = new Set([...rpcMapSource.matchAll(/^\s{2}([a-z0-9_]+):/gm)].map((match) => match[1]!))

    async function walk(dir: string): Promise<string[]> {
      const entries = await readdir(dir, { withFileTypes: true })
      const files: string[] = []
      for (const entry of entries) {
        const full = join(dir, entry.name)
        if (entry.isDirectory()) {
          if (full.endsWith('shared/generated/rust')) continue
          files.push(...(await walk(full)))
        } else if (/\.(ts|vue)$/.test(entry.name)) {
          files.push(full)
        }
      }
      return files
    }

    const arg = String.raw`(?:\{[^}]*\}|[^,]+)`
    const patterns = [
      /\.rpc\(\s*['"]([a-z0-9_]+)['"]/g,
      new RegExp(String.raw`\bscopedRpc\(\s*${arg},\s*['"]([a-z0-9_]+)['"]`, 'g'),
      new RegExp(String.raw`\bsessionRequest\(\s*${arg},\s*${arg},\s*['"]([a-z0-9_]+)['"]`, 'g'),
      new RegExp(String.raw`\bexchangeRpc\(\s*${arg},\s*['"]([a-z0-9_]+)['"]`, 'g'),
      new RegExp(String.raw`\bcourseRpc\(\s*${arg},\s*['"]([a-z0-9_]+)['"]`, 'g'),
      new RegExp(String.raw`\bacademyRpc\(\s*${arg},\s*['"]([a-z0-9_]+)['"]`, 'g'),
      new RegExp(String.raw`\bportalRpc\(\s*${arg},\s*['"]([a-z0-9_]+)['"]`, 'g'),
      new RegExp(String.raw`\bworkspaceRpc\(\s*${arg},\s*['"]([a-z0-9_]+)['"]`, 'g'),
      new RegExp(String.raw`\brpcCall\(\s*${arg},\s*['"]([a-z0-9_]+)['"]`, 'g'),
    ]
    const localLibWrapperPattern = new RegExp(
      String.raw`\b(?:rpc|request)\(\s*(?:${arg},\s*)?['"]([a-z0-9_]+)['"]`,
      'g',
    )
    const libRoot = join(root, 'app/lib')
    const discovered = new Set<string>()
    for (const file of [...(await walk(join(root, 'app'))), ...(await walk(join(root, 'shared')))]) {
      const source = await readFile(file, 'utf8')
      for (const pattern of patterns) {
        for (const match of source.matchAll(pattern)) {
          if (match[1]) discovered.add(match[1])
        }
      }
      if (file.startsWith(libRoot) && /\.rpc\(/.test(source)) {
        for (const match of source.matchAll(localLibWrapperPattern)) {
          if (match[1]) discovered.add(match[1])
        }
      }
    }

    const missing = [...discovered].filter((name) => !known.has(name)).sort()
    expect(discovered.size).toBeGreaterThan(0)
    expect(missing).toEqual([])
  })
})
