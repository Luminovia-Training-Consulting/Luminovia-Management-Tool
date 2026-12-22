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
import { join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

const frontendRoot = resolve(fileURLToPath(new URL('..', import.meta.url)))
const repoRoot = resolve(frontendRoot, '..')
const sourceDir = join(frontendRoot, '.output', 'public')
const targetDir = join(repoRoot, 'dist')
const staleFrontendDist = join(frontendRoot, 'dist')
const checkBudget = process.argv.includes('--budget')

const maxSingleGzipBytes = 600 * 1024
const maxTotalGzipBytes = 1500 * 1024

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

if (!existsSync(sourceDir)) {
  throw new Error(`Missing Nuxt static output directory: ${sourceDir}`)
}

removeIfSymlink(staleFrontendDist)
rmSync(targetDir, { recursive: true, force: true })
copyTreeRejectingSymlinks(sourceDir, targetDir)

for (const required of ['index.html', 'theme.js', 'push-sw.js', 'sw.js', 'manifest.webmanifest', 'assets']) {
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

function externalizeRuntimeConfigAndCheckCsp(rootDir: string): void {
  const assetsDir = join(rootDir, 'assets')
  const htmlFiles = collectHtmlFiles(rootDir)
  const writtenScripts = new Map<string, string>()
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

    for (const match of updated.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/gi)) {
      const attrs = match[1] ?? ''
      const body = (match[2] ?? '').trim()
      const type = readAttr(attrs, 'type')?.trim().toLowerCase() ?? null
      const src = readAttr(attrs, 'src')?.trim() ?? null
      const isDataJson = type === 'application/json' && src === null
      const isSameOriginExternal = src !== null && src.startsWith('/') && !src.startsWith('//') && body === ''
      if (!isDataJson && !isSameOriginExternal) {
        throw new Error(
          `Strict script-src 'self' CSP check failed in dist/${rel}: disallowed <script${attrs}> tag`,
        )
      }
    }
  }

  if (indexExternalized < 1) {
    throw new Error('Expected dist/index.html to contain a Nuxt runtime config script to externalize')
  }
  console.log(
    `Externalized ${writtenScripts.size} runtime config script(s) and verified strict script-src 'self' across ${htmlFiles.length} HTML file(s)`,
  )
}

externalizeRuntimeConfigAndCheckCsp(targetDir)

console.log(`Synced ${relative(repoRoot, sourceDir)} -> ${relative(repoRoot, targetDir)}`)

if (checkBudget) {
  const assetFiles = collectAssetFiles(join(targetDir, 'assets'))
  let totalGzipBytes = 0
  const oversized: AssetSize[] = []
  const sizes: AssetSize[] = []

  for (const file of assetFiles) {
    const gzipBytes = gzipSync(readFileSync(file)).byteLength
    totalGzipBytes += gzipBytes
    const rel = relative(targetDir, file)
    sizes.push({ rel, gzipBytes })
    if (gzipBytes > maxSingleGzipBytes) {
      oversized.push({ rel, gzipBytes })
    }
  }

  sizes.sort((a, b) => b.gzipBytes - a.gzipBytes)
  const largest = sizes[0]
  console.log(
    `Budget check: ${sizes.length} JS/CSS assets, total ${formatKiB(totalGzipBytes)} gzipped (limit ${formatKiB(maxTotalGzipBytes)}), largest ${largest ? `${largest.rel} (${formatKiB(largest.gzipBytes)})` : 'none'} (limit ${formatKiB(maxSingleGzipBytes)})`,
  )
  for (const item of sizes.slice(0, 8)) {
    console.log(`  - ${item.rel}: ${formatKiB(item.gzipBytes)} gzip`)
  }

  if (oversized.length > 0) {
    throw new Error(
      `Single JS/CSS asset exceeds ${formatKiB(maxSingleGzipBytes)} gzipped: ${oversized.map((item) => `${item.rel} (${formatKiB(item.gzipBytes)})`).join(', ')}`,
    )
  }
  if (totalGzipBytes > maxTotalGzipBytes) {
    throw new Error(
      `Total JS/CSS assets in dist/assets/ exceed ${formatKiB(maxTotalGzipBytes)} gzipped: ${formatKiB(totalGzipBytes)}`,
    )
  }
}
