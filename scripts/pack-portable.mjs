import { execFile } from 'node:child_process'
import crypto from 'node:crypto'
import fs from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const __dirname = path.dirname(fileURLToPath(import.meta.url))
const rootDir = path.resolve(__dirname, '..')
const targetReleaseDir = path.join(rootDir, 'src-tauri', 'target', 'release')
const outputRoot = path.join(rootDir, 'release', 'portable')
const portableDir = path.join(outputRoot, 'ProjectStage')
const portableZip = path.join(outputRoot, 'ProjectStage-Windows-Portable.zip')

const releaseEntries = await fs.readdir(targetReleaseDir, { withFileTypes: true })
const executables = releaseEntries
  .filter((entry) => entry.isFile() && entry.name.toLowerCase().endsWith('.exe'))
  .map((entry) => entry.name)
  .filter((name) => !name.toLowerCase().includes('uninstall'))

if (!executables.length) {
  throw new Error(`No built Tauri executable was found in ${targetReleaseDir}. Run "npm run tauri:build" first.`)
}

const sourceExecutable = path.join(targetReleaseDir, executables[0])
await fs.rm(portableDir, { recursive: true, force: true })
await fs.mkdir(path.join(portableDir, 'data'), { recursive: true })
await fs.copyFile(sourceExecutable, path.join(portableDir, 'ProjectStage.exe'))
await fs.writeFile(path.join(portableDir, 'LEIAME.txt'), buildPortableReadme(), 'utf8')
// The GPL-3.0 license travels with every copy.
await fs.copyFile(path.join(rootDir, 'LICENSE'), path.join(portableDir, 'LICENSE.txt'))
await fs.copyFile(
  path.join(rootDir, 'THIRD-PARTY-NOTICES.md'),
  path.join(portableDir, 'THIRD-PARTY-NOTICES.txt'),
)

await compressDirectory(portableDir, portableZip)
console.log(`Portable build created:\n- ${portableDir}\n- ${portableZip}`)
await signRelease(portableZip)

async function signRelease(zipPath) {
  const signaturePath = `${zipPath}.sig`
  await fs.rm(signaturePath, { force: true })

  let keyPem = null
  const envPem = process.env.PROJECT_STAGE_SIGNING_KEY_PEM?.trim()
  if (envPem) {
    keyPem = Buffer.from(envPem, 'utf8')
  } else {
    const keyPath =
      process.env.PROJECT_STAGE_SIGNING_KEY ||
      path.join(os.homedir(), '.project-stage', 'release-signing-key.pem')
    try {
      keyPem = await fs.readFile(keyPath)
    } catch {
      console.warn(
        `\n*** UNSIGNED BUILD: no signing key at ${keyPath}.\n` +
          '*** Portable zip built successfully without detached signature.\n',
      )
      return false
    }
  }

  const signature = crypto.sign(null, await fs.readFile(zipPath), crypto.createPrivateKey(keyPem))
  await fs.writeFile(signaturePath, signature.toString('base64'), 'utf8')
  console.log(`- ${signaturePath} (signed)`)
  return true
}

function buildPortableReadme() {
  return [
    'Project Stage',
    '=============',
    '',
    'Pedidos de música para lives na Twitch tocados no Apple Music.',
    'Baseado no AppleCrap (GPL-3.0) por KerdyLives.',
    '',
    'Como começar:',
    '1. Extraia esta pasta para um local com permissão de escrita (não use Arquivos de Programas).',
    '2. Execute "ProjectStage.exe". Se o Windows SmartScreen avisar na primeira vez,',
    '   clique em "Mais informações" e depois em "Executar assim mesmo".',
    '3. Siga os 3 passos no app: faça login no Apple Music, entre na Twitch pelo código',
    '   (Client ID público já embutido) e conecte no chat.',
    '',
    'Seus ajustes, histórico, fila e credenciais criptografadas ficam na pasta "data".',
    'Requisitos: Windows 10/11 com WebView2 e assinatura ativa do Apple Music.',
    '',
    'Comandos no chat:',
    '  !sr <música ou link>  — pede uma música (Apple Music, Spotify, YouTube, YouTube Music)',
    '  !remove               — remove seu último pedido',
    '  !song                 — mostra a música tocando agora',
    '  !queue                — mostra sua posição e as próximas da fila',
    '  !listen               — instruções do modo Ouvir Juntos',
    '  !skip                 — pula a música atual (somente mods e streamer)',
    '',
    'OBS Studio:',
    '  Overlay 560x240 (Fonte Navegador): http://127.0.0.1:4747/',
    '  Painel Dock do OBS: copie a URL autenticada na aba Overlay & Dock do app.',
    '',
    'Licença: GNU General Public License v3.0 (veja LICENSE.txt).',
    'Fork: https://github.com/Delte-Hub/project-stage',
    'Projeto original: https://github.com/kerdylives-beep/applecrap',
    '',
  ].join('\r\n')
}

function compressDirectory(sourceDir, outputZip) {
  if (process.platform === 'win32') {
    const command = [
      "$ErrorActionPreference = 'Stop'",
      'Add-Type -AssemblyName System.IO.Compression.FileSystem',
      `if (Test-Path -LiteralPath '${outputZip}') { Remove-Item -LiteralPath '${outputZip}' -Force }`,
      `[System.IO.Compression.ZipFile]::CreateFromDirectory('${sourceDir}', '${outputZip}', [System.IO.Compression.CompressionLevel]::Optimal, $false)`,
    ].join('; ')

    return new Promise((resolve, reject) => {
      execFile(
        'powershell.exe',
        ['-NoProfile', '-NonInteractive', '-Command', command],
        (error, stdout, stderr) => {
          if (error) {
            reject(new Error(stderr || stdout || error.message))
            return
          }
          resolve()
        },
      )
    })
  }
  return new Promise((resolve, reject) => {
    execFile('zip', ['-r', outputZip, '.'], { cwd: sourceDir }, (error, stdout, stderr) => {
      if (error) reject(new Error(stderr || stdout || error.message))
      else resolve()
    })
  })
}
