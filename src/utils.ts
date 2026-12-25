import { APP_NAME, FORK_REPO_URL } from './branding'
import type { AppState, LogEntry, ProbeSnapshot, QueueItem } from './types'

export type PlayerConnectionState = 'connected' | 'loading' | 'sign-in-required' | 'disconnected'

export function playerConnectionState(probe: ProbeSnapshot): PlayerConnectionState {
  if (probe.source !== 'apple-music-web') {
    return 'disconnected'
  }

  switch (probe.status) {
    case 'SignInRequired':
      return 'sign-in-required'
    case 'Loading':
      return 'loading'
    case 'Disconnected':
      return 'disconnected'
    default:
      return 'connected'
  }
}

export function playerStatusLabel(state: PlayerConnectionState) {
  switch (state) {
    case 'connected':
      return 'Conectado'
    case 'loading':
      return 'Carregando'
    case 'sign-in-required':
      return 'Login necessário'
    case 'disconnected':
      return 'Desconectado'
  }
}

export function playerNowPlayingLine(probe: ProbeSnapshot) {
  if (probe.title) {
    return probe.artist ? `${probe.title} — ${probe.artist}` : probe.title
  }

  if (probe.status && probe.status !== 'Unknown') {
    return probe.status
  }

  return 'Nada tocando no momento.'
}

export function formatDuration(durationMs: number | null) {
  if (!durationMs) {
    return 'Duração desconhecida'
  }

  const totalSeconds = Math.max(0, Math.round(durationMs / 1000))
  const minutes = Math.floor(totalSeconds / 60)
  const seconds = totalSeconds % 60
  return `${minutes}:${seconds.toString().padStart(2, '0')}`
}

export function formatTimestamp(value: string | null) {
  if (!value) {
    return 'Nunca'
  }

  return new Intl.DateTimeFormat('pt-BR', {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  }).format(new Date(value))
}

export function queueHeadline(item: QueueItem) {
  return item.track ? `${item.track.title} - ${item.track.artistName}` : item.query
}

export function queueSubline(item: QueueItem) {
  if (item.handoffState === 'failed-dispatch' && item.handoffNote) {
    return item.handoffNote
  }

  if (
    (item.handoffState === 'ready-to-send' ||
      item.handoffState === 'sent-to-player' ||
      item.handoffState === 'confirmed-playing') &&
    item.handoffNote
  ) {
    return item.handoffNote
  }

  if (item.explicitRestricted) {
    return 'Restrita pela conta do Apple Music — requer atenção'
  }

  if (item.requiresManualReview || !item.track) {
    return 'Revisão manual necessária no Apple Music'
  }

  const pieces = [
    item.track.albumName,
    formatDuration(item.track.durationMs),
    item.matchConfidence !== null ? `${Math.round(item.matchConfidence * 100)}% match` : null,
  ].filter(Boolean)
  return pieces.join(' | ')
}

export function queueStatusLabel(item: QueueItem) {
  if (item.handoffState === 'manual-review' || item.requiresManualReview || item.resolution === 'manual-review') {
    return 'Revisar'
  }

  if (item.handoffState === 'failed-dispatch') {
    return 'Tentar de novo'
  }

  if (item.handoffState === 'confirmed-playing') {
    return 'Tocando'
  }

  if (item.handoffState === 'sent-to-player') {
    return 'Enviada'
  }

  if (item.handoffState === 'ready-to-send') {
    return 'Pronta'
  }

  if (item.handoffState === 'pending-match') {
    return 'Pendente'
  }

  return 'Na fila'
}

export function queueStatusTone(item: QueueItem) {
  if (item.handoffState === 'manual-review' || item.requiresManualReview || item.handoffState === 'failed-dispatch') {
    return 'warn'
  }

  if (item.handoffState === 'ready-to-send' || item.handoffState === 'sent-to-player' || item.handoffState === 'confirmed-playing') {
    return 'good'
  }

  return 'neutral'
}

export function logSummary(logs: LogEntry[]) {
  if (!logs.length) {
    return 'Nenhum evento registrado ainda.'
  }

  return logs
    .slice(0, 20)
    .map((entry) => `[${entry.level.toUpperCase()}] ${formatTimestamp(entry.timestamp)} ${entry.message}`)
    .join('\n')
}

export function buildDebugSummary(state: AppState) {
  const headline = [
    `App: ${APP_NAME}`,
    `Storage: ${state.storage.mode} (${state.storage.dataDir})`,
    `Bot: ${state.botStatus.status} (${state.botStatus.channel || 'sem canal'})`,
    `Comando: ${state.settings.twitch.requestCommand || '!sr'}`,
    `Links: ${state.settings.requestLimits.allowLinks ? 'permitidos' : 'bloqueados'}`,
    `Fila: ${state.stats.totalRequests} item(ns) | Pagos pendentes: ${state.paidRequests.length}`,
    `Player: ${state.probe.status || 'Desconhecido'} (${state.probe.source || 'inativo'})`,
    `Fila automática: ${state.settings.player.autoQueue ? 'ligada' : 'desligada'}`,
  ].join('\n')

  return [headline, '', logSummary(state.logs)].join('\n')
}

export function buildFeedbackMailto(state: AppState, reportPath?: string) {
  const subject = `${APP_NAME} — relatório de problema`
  const body = [
    ...(reportPath ? [`Anexe o arquivo de diagnóstico aberto no Explorador:`, reportPath, ''] : []),
    `Repositório: ${FORK_REPO_URL}`,
    '',
    'O que aconteceu:',
    '',
    '--- Resumo de diagnóstico ---',
    buildDebugSummary(state),
  ].join('\n')

  return `mailto:?subject=${encodeURIComponent(subject)}&body=${encodeURIComponent(body)}`
}

export function clampText(value: string, max = 120) {
  if (value.length <= max) {
    return value
  }

  return `${value.slice(0, max - 3)}...`
}

export function emptyStateMessage(command: string) {
  const variants = [
    'A fila está vazia. Bora colocar o chat para pedir músicas.',
    `Nenhuma música na fila ainda. Avise o chat para usar ${command}.`,
    'Tudo livre na fila. Aguardando o próximo pedido.',
  ]

  const index = new Date().getMinutes() % variants.length
  return variants[index]
}
