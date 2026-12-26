import { createHash } from 'node:crypto'
import {
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { isAbsolute, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

const frontendRoot = resolve(fileURLToPath(new URL('..', import.meta.url)))
const repoRoot = resolve(frontendRoot, '..')
const sourceDir = join(frontendRoot, '.output', 'public')
const targetDir = join(repoRoot, 'dist')
const staleFrontendDist = join(frontendRoot, 'dist')
const checkBudget = process.argv.includes('--budget')

const maxSingleGzipBytes = 600 * 1024
const maxInitialEntryGzipBytes = 250 * 1024

interface AssetSize {
  rel: string
  gzipBytes: number
}

function removeIfSymlink(path: string): void {
  try {
    if (lstatSync(path).isSymbolicLink()) {
      rmSync(path, { force: true })
    }
  } catch (error: unknown) {
    if (error instanceof Error && 'code' in error && error.code === 'ENOENT') return
    throw error
  }
}

function copyTreeRejectingSymlinks(from: string, to: string): void {
  const fromStat = lstatSync(from)
  if (fromStat.isSymbolicLink()) {
    throw new Error(`Refusing to copy symlink: ${from}`)
  }
  if (!fromStat.isDirectory()) {
    throw new Error(`Expected directory: ${from}`)
  }
  mkdirSync(to, { recursive: true })
  for (const entry of readdirSync(from)) {
    const srcPath = join(from, entry)
    const dstPath = join(to, entry)
    const stat = lstatSync(srcPath)
    if (stat.isSymbolicLink()) {
      throw new Error(`Refusing to copy symlink: ${relative(frontendRoot, srcPath)}`)
    }
    if (stat.isDirectory()) {
      copyTreeRejectingSymlinks(srcPath, dstPath)
      continue
    }
    if (!stat.isFile()) {
      throw new Error(`Refusing to copy non-regular entry: ${relative(frontendRoot, srcPath)}`)
    }
    if (entry.endsWith('.map')) continue
    copyFileSync(srcPath, dstPath)
  }
}

const NON_INTERACTIVE_PORTAL_SCHEMES = new Set([
  'websiteIntakeToken',
  'integrationKey',
  'accountPlanningToken',
])
const NON_INTERACTIVE_PORTAL_PATHS = new Set([
  '/functions/v1/website-enquiries',
  '/rest/v1/rpc/issue_company_integration_key',
  '/rest/v1/rpc/issue_scoped_company_integration_key',
  '/rest/v1/rpc/company_course_webhook_subscribe',
  '/rest/v1/rpc/company_accounting_webhook_subscribe',
  '/functions/v1/company-integration',
  '/functions/v1/company-integration/enrolments',
  '/functions/v1/company-integration/participation',
  '/functions/v1/portal-api/v1/token_planning_targets',
  '/functions/v1/portal-api/v1/token_planning_plan',
])
const NON_INTERACTIVE_ACADEMY_SCHEMES = new Set(['integrationKey'])
const NON_INTERACTIVE_ACADEMY_PATHS = new Set([
  '/rest/v1/rpc/issue_company_integration_key',
  '/rest/v1/rpc/issue_scoped_company_integration_key',
  '/rest/v1/rpc/academy_subscribe_course_webhook',
])

export type OpenApiEdition = 'internal' | 'customer-self-hosted' | 'customer-managed'

export interface OpenApiEmissionOptions {
  edition?: string
  installationId?: string
  backendUrl?: string
  repoRootDir?: string
}

export interface OpenApiDocumentPair {
  edition: OpenApiEdition
  openApiPath: '/api/openapi.json'
  explorerPath: '/api/explorer.json'
  openApiJson: string
  explorerJson: string
}

type JsonObject = Record<string, unknown>

function isJsonObject(value: unknown): value is JsonObject {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

export function resolveOpenApiEdition(rawEdition?: string): OpenApiEdition {
  const normalized = (rawEdition ?? 'internal').trim() || 'internal'
  if (normalized === 'customer-self-hosted' || normalized === 'customer-managed') {
    return normalized
  }
  if (normalized === 'internal') {
    return 'internal'
  }
  throw new Error(`Unsupported installation edition for OpenAPI emission: ${normalized}`)
}

function readRegularJson(path: string): JsonObject {
  const stat = lstatSync(path)
  if (stat.isSymbolicLink() || !stat.isFile()) {
    throw new Error(`Refusing to read non-regular OpenAPI contract: ${path}`)
  }
  const parsed: unknown = JSON.parse(readFileSync(path, 'utf8'))
  if (!isJsonObject(parsed) || !isJsonObject(parsed.paths)) {
    throw new Error(`Invalid OpenAPI contract document: ${path}`)
  }
  return parsed
}

function onlyUsesExcludedSchemes(operation: JsonObject, excluded: ReadonlySet<string>): boolean {
  const security = operation.security
  if (!Array.isArray(security) || security.length === 0) return false
  return security.every(
    (entry) =>
      isJsonObject(entry) &&
      Object.keys(entry).length > 0 &&
      Object.keys(entry).some((scheme) => excluded.has(scheme)),
  )
}

function projectInteractiveExplorer(
  source: JsonObject,
  excludedPaths: ReadonlySet<string>,
  excludedSchemes: ReadonlySet<string>,
  internal: boolean,
): JsonObject {
  const paths = isJsonObject(source.paths) ? source.paths : {}
  const filteredPaths: JsonObject = {}
  for (const [pathKey, rawMethods] of Object.entries(paths)) {
    if (excludedPaths.has(pathKey) || !isJsonObject(rawMethods)) continue
    const keptMethods: JsonObject = {}
    for (const [method, rawOperation] of Object.entries(rawMethods)) {
      if (!isJsonObject(rawOperation)) continue
      if (internal && rawOperation.deprecated === true) continue
      if (!internal && rawOperation['x-portal-document-only'] === true) continue
      if (onlyUsesExcludedSchemes(rawOperation, excludedSchemes)) continue
      keptMethods[method] = rawOperation
    }
    if (Object.keys(keptMethods).length > 0) {
      filteredPaths[pathKey] = keptMethods
    }
  }
  const result: JsonObject = { ...source, paths: filteredPaths }
  delete result.webhooks
  if (isJsonObject(source.components) && isJsonObject(source.components.securitySchemes)) {
    const securitySchemes: JsonObject = {}
    for (const [name, scheme] of Object.entries(source.components.securitySchemes)) {
      if (!excludedSchemes.has(name)) {
        securitySchemes[name] = scheme
      }
    }
    result.components = { ...source.components, securitySchemes }
  }
  return result
}

export function buildOpenApiDocuments(options: OpenApiEmissionOptions = {}): OpenApiDocumentPair {
  const root = options.repoRootDir ?? repoRoot
  const edition = resolveOpenApiEdition(options.edition ?? process.env.NUXT_PUBLIC_INSTALLATION_EDITION)
  const internal = edition === 'internal'
  const contractFile = internal ? 'portal-openapi.generated.json' : 'academy-openapi.generated.json'
  const sourcePath = join(root, 'backend', 'src', 'contracts', contractFile)
  const doc = readRegularJson(sourcePath)
  const rawBackend =
    options.backendUrl ?? process.env.NUXT_PUBLIC_SUPABASE_URL ?? process.env.VITE_SUPABASE_URL ?? ''
  const serverUrl = rawBackend.trim().replace(/\/+$/, '') || '/'
  doc.servers = [{ url: serverUrl }]
  if (!internal) {
    const installationId = (options.installationId ?? process.env.NUXT_PUBLIC_INSTALLATION_ID ?? '').trim()
    doc['x-portal-installation'] = {
      installation_id: installationId || null,
      edition,
      customer_ready: false,
    }
  }
  const explorer = internal
    ? projectInteractiveExplorer(doc, NON_INTERACTIVE_PORTAL_PATHS, NON_INTERACTIVE_PORTAL_SCHEMES, true)
    : projectInteractiveExplorer(doc, NON_INTERACTIVE_ACADEMY_PATHS, NON_INTERACTIVE_ACADEMY_SCHEMES, false)
  return {
    edition,
    openApiPath: '/api/openapi.json',
    explorerPath: '/api/explorer.json',
    openApiJson: `${JSON.stringify(doc, null, internal ? 0 : 2)}\n`,
    explorerJson: `${JSON.stringify(explorer)}\n`,
  }
}

export function emitOpenApiDocuments(
  distDir: string,
  options: OpenApiEmissionOptions = {},
): OpenApiDocumentPair {
  const pair = buildOpenApiDocuments(options)
  const apiDir = join(distDir, 'api')
  if (existsSync(apiDir)) {
    const stat = lstatSync(apiDir)
    if (stat.isSymbolicLink() || !stat.isDirectory()) {
      throw new Error(`Refusing to write OpenAPI assets into non-directory: ${apiDir}`)
    }
  } else {
    mkdirSync(apiDir, { recursive: true })
  }
  for (const [name, content] of [
    ['openapi.json', pair.openApiJson],
    ['explorer.json', pair.explorerJson],
  ] as const) {
    const outPath = join(apiDir, name)
    removeIfSymlink(outPath)
    writeFileSync(outPath, content, 'utf8')
  }
  return pair
}

function collectAssetFiles(dir: string): string[] {
  const files: string[] = []
  for (const entry of readdirSync(dir)) {
    const fullPath = join(dir, entry)
    const stat = statSync(fullPath)
    if (stat.isDirectory()) {
      files.push(...collectAssetFiles(fullPath))
    } else if (stat.isFile() && /\.(?:js|css)$/.test(entry)) {
      files.push(fullPath)
    }
  }
  return files
}

function formatKiB(bytes: number): string {
  return `${(bytes / 1024).toFixed(1)} KiB`
}

const isDirectExecution =
  typeof process.argv[1] === 'string' && resolve(process.argv[1]) === fileURLToPath(import.meta.url)

function runSyncDist(): void {
  if (!existsSync(sourceDir)) {
    throw new Error(`Missing Nuxt static output directory: ${sourceDir}`)
  }

  removeIfSymlink(staleFrontendDist)
  rmSync(targetDir, { recursive: true, force: true })
  copyTreeRejectingSymlinks(sourceDir, targetDir)

  const emitted = emitOpenApiDocuments(targetDir)
  console.log(`Emitted ${emitted.openApiPath} and ${emitted.explorerPath} for edition ${emitted.edition}`)

  const requiredFiles = [
    'index.html',
    'theme.js',
    'push-sw.js',
    'sw.js',
    'manifest.webmanifest',
    'assets',
    'api/openapi.json',
    'api/explorer.json',
  ]
  for (const required of requiredFiles) {
    const fullPath = join(targetDir, required)
    if (!existsSync(fullPath)) {
      throw new Error(`Missing required build output: dist/${required}`)
    }
  }

  if (!statSync(join(targetDir, 'assets')).isDirectory()) {
    throw new Error('Expected dist/assets/ to be a directory')
  }

  function collectHtmlFiles(dir: string): string[] {
    const files: string[] = []
    for (const entry of readdirSync(dir)) {
      const fullPath = join(dir, entry)
      const stat = statSync(fullPath)
      if (stat.isDirectory()) {
        files.push(...collectHtmlFiles(fullPath))
      } else if (stat.isFile() && entry.endsWith('.html')) {
        files.push(fullPath)
      }
    }
    return files
  }

  function readAttr(attrs: string, name: string): string | null {
    const pattern = new RegExp(`(?:^|\\s)${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)'|([^\\s>]+))`, 'i')
    const match = attrs.match(pattern)
    return match ? (match[1] ?? match[2] ?? match[3] ?? '') : null
  }

  interface ScriptIntegrityHashes {
    sha256: string
    sha384: string
  }

  function externalizeRuntimeConfigAndCheckCsp(rootDir: string): void {
    const assetsDir = join(rootDir, 'assets')
    const htmlFiles = collectHtmlFiles(rootDir)
    const writtenScripts = new Map<string, string>()
    const referencedScripts = new Set<string>()
    let indexExternalized = 0

    for (const htmlFile of htmlFiles) {
      const rel = relative(rootDir, htmlFile)
      const original = readFileSync(htmlFile, 'utf8')
      let fileExternalized = 0
      const updated = original.replace(
        /<script>(window\.__NUXT__=[\s\S]*?)<\/script>/g,
        (_full: string, payload: string) => {
          const hash = createHash('sha256').update(payload).digest('hex').slice(0, 12)
          const fileName = `runtime-config-${hash}.js`
          if (!writtenScripts.has(fileName)) {
            writeFileSync(join(assetsDir, fileName), payload, 'utf8')
            writtenScripts.set(fileName, payload)
          }
          fileExternalized += 1
          return `<script src="/assets/${fileName}"></script>`
        },
      )
      if (fileExternalized > 0) {
        writeFileSync(htmlFile, updated, 'utf8')
        if (htmlFile === join(rootDir, 'index.html')) {
          indexExternalized += fileExternalized
        }
      }

      for (const match of updated.matchAll(/<meta\b([^>]*)>/gi)) {
        const attrs = match[1] ?? ''
        const httpEquiv = readAttr(attrs, 'http-equiv')?.trim().toLowerCase() ?? ''
        if (httpEquiv === 'content-security-policy' || httpEquiv === 'content-security-policy-report-only') {
          const content = readAttr(attrs, 'content') ?? ''
          if (/unsafe-(?:inline|eval)/i.test(content)) {
            throw new Error(
              `Strict CSP check failed in dist/${rel}: disallowed unsafe-inline/unsafe-eval token in ${httpEquiv} meta tag`,
            )
          }
        }
      }

      for (const match of updated.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/gi)) {
        const attrs = match[1] ?? ''
        const body = (match[2] ?? '').trim()
        const type = readAttr(attrs, 'type')?.trim().toLowerCase() ?? null
        const src = readAttr(attrs, 'src')?.trim() ?? null
        const isDataJson = type === 'application/json' && src === null
        const isSameOriginExternal =
          src !== null && src.startsWith('/') && !src.startsWith('//') && body === ''
        if (!isDataJson && !isSameOriginExternal) {
          throw new Error(
            `Strict script-src 'self' CSP check failed in dist/${rel}: disallowed <script${attrs}> tag`,
          )
        }
        if (isSameOriginExternal && src !== null) {
          const cleanSrc = src.split(/[?#]/, 1)[0] ?? ''
          if (!cleanSrc.startsWith('/') || cleanSrc.startsWith('//') || cleanSrc.includes('\0')) {
            throw new Error(
              `Strict script-src 'self' CSP check failed in dist/${rel}: invalid script src ${src}`,
            )
          }
          referencedScripts.add(cleanSrc)
        }
      }
    }

    if (indexExternalized < 1) {
      throw new Error('Expected dist/index.html to contain a Nuxt runtime config script to externalize')
    }

    const sortedScripts = Array.from(referencedScripts).sort((a, b) => (a < b ? -1 : a > b ? 1 : 0))
    const scripts: Record<string, ScriptIntegrityHashes> = {}
    for (const scriptUrl of sortedScripts) {
      const scriptPath = resolve(rootDir, scriptUrl.slice(1))
      const relFromRoot = relative(rootDir, scriptPath)
      if (relFromRoot === '' || relFromRoot.startsWith('..') || isAbsolute(relFromRoot)) {
        throw new Error(`Strict CSP check failed: script path escapes dist/: ${scriptUrl}`)
      }
      if (!existsSync(scriptPath)) {
        throw new Error(`Strict CSP check failed: missing referenced script dist/${relFromRoot}`)
      }
      const stat = lstatSync(scriptPath)
      if (stat.isSymbolicLink() || !stat.isFile()) {
        throw new Error(`Strict CSP check failed: script is not a regular file: dist/${relFromRoot}`)
      }
      const bytes = readFileSync(scriptPath)
      scripts[scriptUrl] = {
        sha256: `sha256-${createHash('sha256').update(bytes).digest('base64')}`,
        sha384: `sha384-${createHash('sha384').update(bytes).digest('base64')}`,
      }
    }

    const cspManifestPath = join(rootDir, 'csp-hashes.json')
    removeIfSymlink(cspManifestPath)
    writeFileSync(cspManifestPath, `${JSON.stringify({ version: 1, scripts }, null, 2)}\n`, 'utf8')

    console.log(
      `Externalized ${writtenScripts.size} runtime config script(s), verified strict script-src 'self' across ${htmlFiles.length} HTML file(s), and wrote dist/csp-hashes.json for ${sortedScripts.length} script(s)`,
    )
  }

  externalizeRuntimeConfigAndCheckCsp(targetDir)

  console.log(`Synced ${relative(repoRoot, sourceDir)} -> ${relative(repoRoot, targetDir)}`)

  function collectInitialEntryAssets(rootDir: string): string[] {
    const indexPath = join(rootDir, 'index.html')
    const html = readFileSync(indexPath, 'utf8').replace(
      /<template\b[^>]*data-nuxt-prefetch[^>]*>[\s\S]*?<\/template>/gi,
      '',
    )
    const seen = new Set<string>()
    const files: string[] = []
    for (const match of html.matchAll(/<(?:script|link)\b([^>]*)>/gi)) {
      const attrs = match[1] ?? ''
      const rel = readAttr(attrs, 'rel')?.trim().toLowerCase() ?? ''
      if (rel === 'prefetch' || rel === 'manifest' || rel === 'icon' || rel === 'apple-touch-icon') continue
      const rawUrl = readAttr(attrs, 'src')?.trim() ?? readAttr(attrs, 'href')?.trim() ?? ''
      if (!rawUrl || !rawUrl.startsWith('/') || rawUrl.startsWith('//')) continue
      const cleanUrl = rawUrl.split(/[?#]/, 1)[0] ?? ''
      if (!/\.(?:js|css)$/.test(cleanUrl) || seen.has(cleanUrl)) continue
      seen.add(cleanUrl)
      const fullPath = join(rootDir, cleanUrl.slice(1))
      if (existsSync(fullPath) && statSync(fullPath).isFile()) {
        files.push(fullPath)
      }
    }
    return files
  }

  if (checkBudget) {
    const assetFiles = collectAssetFiles(join(targetDir, 'assets'))
    const initialFiles = collectInitialEntryAssets(targetDir)
    if (initialFiles.length === 0) {
      throw new Error('Expected dist/index.html to reference at least one initial JS/CSS asset')
    }

    let totalGzipBytes = 0
    const oversized: AssetSize[] = []
    const sizes: AssetSize[] = []
    const gzipByRel = new Map<string, number>()

    for (const file of assetFiles) {
      const gzipBytes = gzipSync(readFileSync(file)).byteLength
      totalGzipBytes += gzipBytes
      const rel = relative(targetDir, file)
      gzipByRel.set(rel, gzipBytes)
      sizes.push({ rel, gzipBytes })
      if (gzipBytes > maxSingleGzipBytes) {
        oversized.push({ rel, gzipBytes })
      }
    }

    let initialEntryGzipBytes = 0
    const initialSizes: AssetSize[] = []
    for (const file of initialFiles) {
      const rel = relative(targetDir, file)
      const gzipBytes = gzipByRel.get(rel) ?? gzipSync(readFileSync(file)).byteLength
      initialEntryGzipBytes += gzipBytes
      initialSizes.push({ rel, gzipBytes })
    }

    sizes.sort((a, b) => b.gzipBytes - a.gzipBytes)
    initialSizes.sort((a, b) => b.gzipBytes - a.gzipBytes)
    const largest = sizes[0]
    console.log(
      `Budget check: initial entry ${initialSizes.length} assets = ${formatKiB(initialEntryGzipBytes)} gzipped (limit ${formatKiB(maxInitialEntryGzipBytes)}), all chunks ${sizes.length} assets = ${formatKiB(totalGzipBytes)} gzipped (info), largest ${largest ? `${largest.rel} (${formatKiB(largest.gzipBytes)})` : 'none'} (limit ${formatKiB(maxSingleGzipBytes)})`,
    )
    console.log('Top initial entry assets:')
    for (const item of initialSizes.slice(0, 8)) {
      console.log(`  - ${item.rel}: ${formatKiB(item.gzipBytes)} gzip`)
    }
    console.log('Top overall chunks:')
    for (const item of sizes.slice(0, 8)) {
      console.log(`  - ${item.rel}: ${formatKiB(item.gzipBytes)} gzip`)
    }

    if (oversized.length > 0) {
      throw new Error(
        `Single JS/CSS asset exceeds ${formatKiB(maxSingleGzipBytes)} gzipped: ${oversized.map((item) => `${item.rel} (${formatKiB(item.gzipBytes)})`).join(', ')}`,
      )
    }
    if (initialEntryGzipBytes > maxInitialEntryGzipBytes) {
      throw new Error(
        `Initial entry/shell assets referenced by dist/index.html exceed ${formatKiB(maxInitialEntryGzipBytes)} gzipped: ${formatKiB(initialEntryGzipBytes)}`,
      )
    }
  }
}

if (isDirectExecution) {
  runSyncDist()
}
