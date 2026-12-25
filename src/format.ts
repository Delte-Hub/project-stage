import type { LogEntry, QueueTier, RequestOrigin } from './types'

export function cx(...values: Array<string | false | null | undefined>) {
  return values.filter(Boolean).join(' ')
}

export function initials(text: string) {
  const words = text
    .replace(/[^\p{L}\p{N}\s]/gu, ' ')
    .split(/\s+/)
    .filter(Boolean)
  const letters = words.slice(0, 2).map((word) => word[0])
  return letters.join('').toUpperCase() || '?'
}

export function formatClock(ms: number | null | undefined) {
  if (ms === null || ms === undefined || !Number.isFinite(ms)) {
    return '–:––'
  }
  const total = Math.max(0, Math.floor(ms / 1000))
  const minutes = Math.floor(total / 60)
  return `${minutes}:${String(total % 60).padStart(2, '0')}`
}

export function sourceLabel(source: string) {
  switch (source) {
    case 'channel-points':
      return 'Pontos do canal'
    case 'pixgg':
      return 'PixGG'
    case 'bits':
      return 'Bits'
    case 'twitch':
      return 'Chat'
    case 'dashboard':
      return 'Adicionado aqui'
    default:
      return source
  }
}

export function originLabel(origin: RequestOrigin | null | undefined) {
  switch (origin) {
    case 'channel-points':
      return 'Pontos do canal'
    case 'pix-gg':
      return 'PixGG'
    case 'bits':
      return 'Bits'
    default:
      return 'Chat'
  }
}

export function tierLabel(tier: QueueTier | undefined) {
  switch (tier) {
    case 'pix-gg':
      return 'PixGG'
    case 'bits':
      return 'Bits'
    case 'sub-vip':
      return 'Sub/VIP'
    default:
      return ''
  }
}

export function formatBrl(value: number | null | undefined) {
  const num = Number(value ?? 0)
  return `R$ ${num.toFixed(2).replace('.', ',')}`
}

export type ActivityMode = 'requests' | 'problems' | 'all'

const REQUEST_EVENT =
  /^(Queued|Adicionada na fila|Pedido|Novo pedido pago|PixGG|Twitch|Channel Points|Removido|Pulada|Nenhuma faixa|Now playing matched|Catching up|Música bloqueada|Artista bloqueado|Playlist Apple Music)/

export function activityEntries(logs: LogEntry[], mode: ActivityMode) {
  switch (mode) {
    case 'requests':
      return logs.filter((entry) => entry.level !== 'debug' && REQUEST_EVENT.test(entry.message))
    case 'problems':
      return logs.filter((entry) => entry.level === 'warn' || entry.level === 'error')
    default:
      return logs
  }
}
