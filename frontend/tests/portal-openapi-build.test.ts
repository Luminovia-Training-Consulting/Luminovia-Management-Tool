import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import { buildOpenApiDocuments, emitOpenApiDocuments } from '../scripts/sync-dist'

const tempDirs: string[] = []

function makeTempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), 'portal-openapi-test-'))
  tempDirs.push(dir)
  return dir
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop()
    if (dir) rmSync(dir, { recursive: true, force: true })
  }
})

describe('portal OpenAPI build emission', () => {
  it('emits valid non-HTML portal openapi.json and filtered explorer.json', () => {
    const dist = makeTempDir()
    const result = emitOpenApiDocuments(dist, {
      edition: 'internal',
      backendUrl: 'https://portal.example.invalid/backend/',
    })

    expect(result.edition).toBe('internal')
    const rawOpenApi = readFileSync(join(dist, 'api', 'openapi.json'), 'utf8')
    const rawExplorer = readFileSync(join(dist, 'api', 'explorer.json'), 'utf8')

    expect(rawOpenApi.trimStart().startsWith('<')).toBe(false)
    expect(rawExplorer.trimStart().startsWith('<')).toBe(false)
    expect(rawOpenApi.trimEnd().includes('\n')).toBe(false)

    const openApi = JSON.parse(rawOpenApi) as {
      openapi: string
      info: { title: string }
      servers: Array<{ url: string }>
      paths: Record<string, Record<string, unknown>>
      webhooks?: Record<string, unknown>
      components?: { securitySchemes?: Record<string, unknown> }
    }
    const explorer = JSON.parse(rawExplorer) as typeof openApi

    expect(openApi.openapi).toBe('3.1.0')
    expect(openApi.info.title).toContain('Portal')
    expect(openApi.servers).toEqual([{ url: 'https://portal.example.invalid/backend' }])
    expect(openApi.webhooks).toBeDefined()
    expect(openApi.paths['/functions/v1/website-enquiries']).toBeDefined()

    expect(explorer.openapi).toBe('3.1.0')
    expect(explorer.info.title).toContain('Portal')
    expect(explorer.servers).toEqual([{ url: 'https://portal.example.invalid/backend' }])
    expect(explorer.webhooks).toBeUndefined()
    expect(explorer.paths['/functions/v1/website-enquiries']).toBeUndefined()
    expect(explorer.paths['/functions/v1/company-integration']).toBeUndefined()
    expect(explorer.paths['/functions/v1/portal-api/v1/token_planning_targets']).toBeUndefined()
    expect(explorer.paths['/rest/v1/rpc/claim_replacement']).toBeUndefined()
    expect(explorer.components?.securitySchemes?.websiteIntakeToken).toBeUndefined()
    expect(explorer.components?.securitySchemes?.integrationKey).toBeUndefined()
    expect(explorer.components?.securitySchemes?.accountPlanningToken).toBeUndefined()
    expect(Object.keys(explorer.paths).length).toBeGreaterThan(100)
  })

  it('emits academy edition documents with installation metadata and excludes doc-only paths from explorer', () => {
    const dist = makeTempDir()
    const installationId = '4f252e76-30c0-4890-9b44-351c754ca240'
    const result = emitOpenApiDocuments(dist, {
      edition: 'customer-self-hosted',
      installationId,
      backendUrl: 'https://academy.example.invalid/backend/',
    })

    expect(result.edition).toBe('customer-self-hosted')
    const rawOpenApi = readFileSync(join(dist, 'api', 'openapi.json'), 'utf8')
    const rawExplorer = readFileSync(join(dist, 'api', 'explorer.json'), 'utf8')

    expect(rawOpenApi.trimStart().startsWith('<')).toBe(false)
    expect(rawExplorer.trimStart().startsWith('<')).toBe(false)

    const openApi = JSON.parse(rawOpenApi) as {
      info: { title: string }
      servers: Array<{ url: string }>
      paths: Record<string, Record<string, unknown>>
      components?: { securitySchemes?: Record<string, unknown> }
      'x-portal-installation'?: { installation_id: string | null; edition: string; customer_ready: boolean }
    }
    const explorer = JSON.parse(rawExplorer) as typeof openApi

    expect(openApi.info.title).toContain('Academy')
    expect(openApi.servers).toEqual([{ url: 'https://academy.example.invalid/backend' }])
    expect(openApi['x-portal-installation']).toEqual({
      installation_id: installationId,
      edition: 'customer-self-hosted',
      customer_ready: false,
    })
    expect(openApi.paths['/functions/v1/mail-admin']).toBeDefined()

    expect(explorer.info.title).toContain('Academy')
    expect(explorer.paths['/functions/v1/mail-admin']).toBeUndefined()
    expect(explorer.paths['/functions/v1/company-integration']).toBeUndefined()
    expect(explorer.components?.securitySchemes?.integrationKey).toBeUndefined()
    expect(explorer['x-portal-installation']).toEqual(openApi['x-portal-installation'])
  })

  it('rejects unsupported editions and refuses symlinked api directories', () => {
    expect(() => buildOpenApiDocuments({ edition: 'unknown-edition' })).toThrow(
      /Unsupported installation edition/,
    )

    const dist = makeTempDir()
    const target = makeTempDir()
    writeFileSync(join(target, 'sentinel'), 'x', 'utf8')
    symlinkSync(target, join(dist, 'api'))
    expect(() => emitOpenApiDocuments(dist, { edition: 'internal' })).toThrow(/non-directory/)
  })
})
