import type { ContractRecordsInput, RegisterExecutedContractInput } from '../../shared/generated/rust'
import { z } from 'zod'
import type { CompanyContext } from './company-directory'
import { scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import { ensureProgress } from './profile'
import { cachedRead, invalidateQueryCache } from './query-cache'

export type { ContractRecordsInput, RegisterExecutedContractInput }

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })
const hash = z.string().regex(/^[0-9a-f]{64}$/)
const contract = z.object({
  id: uuid,
  user_id: uuid,
  user_name: z.string().nullable(),
  kind: z.enum(['master', 'addendum']),
  title: z.string(),
  version: z.number().int().positive(),
  status: z.string(),
  effective_from: instant,
  expires_at: instant.nullable(),
  acknowledged_at: instant.nullable(),
  created_at: instant,
  document_id: uuid.nullable(),
  document_version_id: uuid.nullable(),
  sha256: hash.nullable(),
})
const candidate = z.object({ version_id: uuid, file_name: z.string() })
const person = z.object({ id: uuid, display_name: z.string() })
const pending = z.object({
  id: uuid,
  current_version_id: uuid.nullable(),
  original_name: z.string(),
  scope: z.literal('personal'),
  kind: z.literal('contract'),
  status: z.string(),
  created_at: instant,
  deleted_at: z.null(),
  owner_id: uuid,
})
export type Contract = z.infer<typeof contract>
export type Candidate = z.infer<typeof candidate>
export type Lecturer = z.infer<typeof person>
export type ContractFile = z.infer<typeof pending>
export type ContractDraft = {
  title: string
  kind: 'master' | 'addendum'
  parent: string
  start: string
  end: string
  version: string
}

export async function assertManager(ctx: CompanyContext) {
  if (!ctx.permissions.includes('contracts.manage')) throw new Error('denied')
  const rights = z
    .object({ can_manage_contracts: z.boolean() })
    .parse(await scopedRpc(ctx, 'commercial_access'))
  if (!rights.can_manage_contracts) throw new Error('denied')
}
export async function contractRecords(
  ctx: CompanyContext,
  all: boolean,
  user?: string,
  force = false,
): Promise<Contract[]> {
  if (all && !ctx.permissions.includes('contracts.manage')) throw new Error('denied')
  if (user && (!all || !uuid.safeParse(user).success)) throw new Error('denied')
  return cachedRead(
    {
      userId: ctx.session.user.id,
      key: `contracts:records:${all ? 'all' : 'own'}:${user ?? 'all'}`,
      ttlMs: 20_000,
      force,
      signal: ctx.signal,
    },
    async (signal) => {
      const scopedCtx = { ...ctx, signal }
      if (all) await assertManager(scopedCtx)
      const { client, session } = scopedCtx
      const rows: Contract[] = []
      const seen = new Set<string>()
      for (;;) {
        await assertCurrent(client, session)
        signal.throwIfAborted()
        const request = client.rpc('contract_records', { p_all: all })
        if (user) request.eq('user_id', user)
        const { data, error } = await request
          .order('created_at', { ascending: false })
          .order('version', { ascending: false })
          .order('id')
          .range(rows.length, rows.length + 249)
          .setHeader('Authorization', 'Bearer ' + session.access_token)
          .abortSignal(signal)
        signal.throwIfAborted()
        if (error) throw error
        const page = z.array(contract).max(250).parse(data)
        for (const row of page) {
          if ((!all && row.user_id !== session.user.id) || (user && row.user_id !== user) || seen.has(row.id))
            throw new Error('contract_mismatch')
          seen.add(row.id)
          rows.push(row)
        }
        if (page.length < 250) return rows
      }
    },
  )
}
export async function ownContractFiles(ctx: CompanyContext) {
  const rows: ContractFile[] = []
  for (;;) {
    let last = rows.at(-1)
    const page = z
      .array(pending)
      .max(250)
      .parse(
        await scopedRpc(ctx, 'document_index', {
          p_lookup: 'page',
          owner: ctx.session.user.id,
          kind: 'contract',
          job: null,
          before_at: last?.created_at ?? null,
          before_id: last?.id ?? null,
        }),
      )
    for (const row of page) {
      if (row.owner_id !== ctx.session.user.id) throw new Error('contract_mismatch')
      ensureProgress(last && { at: last.created_at, id: last.id }, { at: row.created_at, id: row.id })
      rows.push(row)
      last = row
    }
    if (page.length < 250) return rows
  }
}
export async function eligibleLecturers(ctx: CompanyContext) {
  await assertManager(ctx)
  const { client, session, signal } = ctx
  const rows: Lecturer[] = []
  const seen = new Set<string>()
  for (;;) {
    const { data, error } = await client
      .rpc('commercial_people')
      .range(rows.length, rows.length + 249)
      .setHeader('Authorization', 'Bearer ' + session.access_token)
      .abortSignal(signal)
    signal.throwIfAborted()
    if (error) throw error
    const page = z.array(person).max(250).parse(data)
    for (const row of page) {
      if (seen.has(row.id)) throw new Error('invalid_cursor')
      seen.add(row.id)
      rows.push(row)
    }
    if (page.length < 250) return rows
  }
}
export async function registrationCandidates(ctx: CompanyContext, user: string) {
  await assertManager(ctx)
  return z.array(candidate).parse(
    await scopedRpc(ctx, 'contract_registration_candidates', {
      p_user_id: uuid.parse(user),
      p_version_id: null,
    }),
  )
}
export async function candidateDetail(ctx: CompanyContext, user: string, version: string) {
  await assertManager(ctx)
  const [file] = z.tuple([candidate.extend({ user_id: uuid, document_id: uuid, sha256: hash })]).parse(
    await scopedRpc(ctx, 'contract_registration_candidates', {
      p_user_id: uuid.parse(user),
      p_version_id: uuid.parse(version),
    }),
  )
  if (file.user_id !== user || file.version_id !== version) throw new Error('contract_mismatch')
  return file
}
export function registrationPayload(
  user: string,
  fields: ContractDraft,
  records: Contract[],
  candidates: Candidate[],
) {
  const start = instant.parse(fields.start)
  const end = fields.end ? instant.parse(fields.end) : null
  if (end && Date.parse(end) <= Date.parse(start)) throw new Error('dates')
  if (!candidates.some((item) => item.version_id === fields.version)) throw new Error('contract_mismatch')
  if (
    fields.kind === 'addendum' &&
    !records.some((row) => row.user_id === user && row.id === fields.parent && row.document_version_id)
  )
    throw new Error('contract_mismatch')
  return {
    p_user_id: uuid.parse(user),
    p_title: z.string().trim().min(1).max(200).parse(fields.title),
    p_document_version_id: uuid.parse(fields.version),
    p_kind: fields.kind,
    p_parent_id: fields.kind === 'addendum' ? uuid.parse(fields.parent) : null,
    p_effective_from: start,
    p_expires_at: end,
  }
}
export async function registerContract(
  ctx: CompanyContext,
  payload: ReturnType<typeof registrationPayload>,
  request: string,
) {
  await assertManager(ctx)
  const id = uuid.parse(
    await scopedRpc(ctx, 'register_executed_contract', { ...payload, p_client_id: uuid.parse(request) }),
  )
  invalidateQueryCache('contracts:')
  return id
}
export async function acknowledge(ctx: CompanyContext, row: Contract, request: string) {
  if (row.user_id !== ctx.session.user.id || !row.document_version_id || row.acknowledged_at)
    throw new Error('denied')
  await scopedRpc(ctx, 'acknowledge_contract', {
    p_contract_id: row.id,
    p_sha256: hash.parse(row.sha256),
    p_client_id: uuid.parse(request),
  })
  invalidateQueryCache('contracts:')
}
export async function setContractStatus(
  ctx: CompanyContext,
  row: Contract,
  prefetched?: readonly Contract[],
) {
  const source = prefetched ?? (await contractRecords(ctx, true, row.user_id, true))
  const fresh = source.find((item) => item.id === row.id)
  if (
    !fresh ||
    fresh.status !== row.status ||
    fresh.version !== row.version ||
    fresh.sha256 !== row.sha256 ||
    fresh.expires_at !== row.expires_at
  )
    throw new Error('changed')
  if (row.status !== 'active' && row.expires_at && Date.parse(row.expires_at) <= Date.now())
    throw new Error('expired')
  await scopedRpc(ctx, 'set_contract_status', {
    p_contract_id: row.id,
    p_status: row.status === 'active' ? 'expired' : 'active',
  })
  invalidateQueryCache('contracts:')
}
export async function authorizedPdf(ctx: CompanyContext, row: Contract) {
  if (!row.document_id || !row.document_version_id || !row.sha256) throw new Error('denied')
  if (row.user_id !== ctx.session.user.id) {
    await assertManager(ctx)
    const [file] = z
      .tuple([z.object({ id: uuid, document_id: uuid })])
      .parse(await scopedRpc(ctx, 'document_index', { p_lookup: 'pdfs', ids: [row.document_version_id] }))
    if (file.id !== row.document_version_id || file.document_id !== row.document_id)
      throw new Error('contract_mismatch')
  }
  return {
    contractId: row.document_id,
    versionId: row.document_version_id,
    sha256: row.sha256,
    name: row.title + '.pdf',
  }
}
