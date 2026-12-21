import {
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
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

function removeIfSymlink(path) {
  try {
    if (lstatSync(path).isSymbolicLink()) {
      rmSync(path, { force: true })
    }
  } catch (error) {
    if (error && error.code === 'ENOENT') return
    throw error
  }
}

function copyTreeRejectingSymlinks(from, to) {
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

function collectAssetFiles(dir) {
  const files = []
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

function formatKiB(bytes) {
  return `${(bytes / 1024).toFixed(1)} KiB`
}

if (!existsSync(sourceDir)) {
  throw new Error(`Missing Nuxt static output directory: ${sourceDir}`)
}

removeIfSymlink(staleFrontendDist)
rmSync(targetDir, { recursive: true, force: true })
copyTreeRejectingSymlinks(sourceDir, targetDir)

for (const required of ['index.html', 'theme.js', 'push-sw.js', 'assets']) {
  const fullPath = join(targetDir, required)
  if (!existsSync(fullPath)) {
    throw new Error(`Missing required build output: dist/${required}`)
  }
}

if (!statSync(join(targetDir, 'assets')).isDirectory()) {
  throw new Error('Expected dist/assets/ to be a directory')
}

console.log(`Synced ${relative(repoRoot, sourceDir)} -> ${relative(repoRoot, targetDir)}`)

if (checkBudget) {
  const assetFiles = collectAssetFiles(join(targetDir, 'assets'))
  let totalGzipBytes = 0
  const oversized = []
  const sizes = []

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
