import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type {
  ApproveRequestPayload,
  AppState,
  AuthSlot,
  CommandResult,
  HistoryEntry,
  LogEntry,
  ManualRequestPayload,
  OpenTrackPayload,
  ProbeResult,
  RankingRow,
  RequestOrigin,
  RetrospectiveReport,
  SaveSettingsPayload,
  SearchResult,
} from './types'

export const appEvents = {
  stateChanged: 'stateChanged',
  logAppended: 'logAppended',
  probeSnapshot: 'probeSnapshot',
} as const

export async function bootstrapApp() {
  return invoke<AppState>('bootstrap_app')
}

export async function saveSettings(payload: SaveSettingsPayload) {
  return invoke<AppState>('save_settings', { payload })
}

export async function connectBot() {
  return invoke<AppState>('connect_bot')
}

export async function disconnectBot() {
  return invoke<AppState>('disconnect_bot')
}

export async function beginTwitchSignIn(slot: AuthSlot) {
  return invoke<AppState>('begin_twitch_sign_in', { slot })
}

export async function cancelTwitchSignIn() {
  return invoke<AppState>('cancel_twitch_sign_in')
}

export async function openTwitchSignInPage() {
  return invoke<CommandResult>('open_twitch_sign_in_page')
}

export async function signOutTwitch(slot: AuthSlot) {
  return invoke<AppState>('sign_out_twitch', { slot })
}

export async function enqueueManualRequest(payload: ManualRequestPayload) {
  return invoke<CommandResult>('enqueue_manual_request', { payload })
}

export async function removeRequest(id: string) {
  return invoke<AppState>('remove_request', { id })
}

export async function clearQueue() {
  return invoke<AppState>('clear_queue')
}

export async function searchAppleMusic(query: string) {
  return invoke<SearchResult>('search_apple_music', { query })
}

export async function openTrack(payload: OpenTrackPayload) {
  return invoke<CommandResult>('open_track', { payload })
}

export async function runProbe() {
  return invoke<ProbeResult>('run_probe')
}

export async function dispatchNextRequest() {
  return invoke<AppState>('dispatch_next_request')
}

export async function approveRequest(payload: ApproveRequestPayload) {
  return invoke<AppState>('approve_request', { payload })
}

export async function sendRequestToManualReview(id: string) {
  return invoke<AppState>('send_request_to_manual_review', { id })
}

export async function exportDiagnostics() {
  return invoke<CommandResult>('export_diagnostics')
}

export async function revealDataFolder() {
  return invoke<CommandResult>('reveal_data_folder')
}

export async function importLegacyState() {
  return invoke<CommandResult>('import_legacy_state')
}

export async function openOverlayPreview() {
  return invoke<CommandResult>('open_overlay_preview')
}

export async function checkForUpdates() {
  return invoke<AppState>('check_for_updates')
}

export type PlayerOp = 'togglePlayPause' | 'skip' | 'previous'

export async function playerControl(op: PlayerOp) {
  return invoke<CommandResult>('player_control', { op })
}

export async function listenStart(channel: string, offsetMs: number) {
  return invoke<AppState>('listen_start', { channel, offsetMs })
}

export async function listenStop() {
  return invoke<AppState>('listen_stop')
}

export async function listenSetOffset(offsetMs: number) {
  return invoke<AppState>('listen_set_offset', { offsetMs })
}

export async function reportProblem() {
  return invoke<CommandResult>('report_problem')
}

export async function dismissAlert(id: string) {
  return invoke<AppState>('dismiss_alert', { id })
}

export async function showPlayer() {
  return invoke('player_show')
}

export async function installUpdate() {
  return invoke<CommandResult>('install_update')
}

export async function savePixggWidgetUrl(url: string) {
  return invoke<AppState>('save_pixgg_widget_url', { url })
}

export async function approvePaidRequest(id: string) {
  return invoke<AppState>('approve_paid_request', { id })
}

export async function dismissPaidRequest(id: string) {
  return invoke<AppState>('dismiss_paid_request', { id })
}

export async function setRequestsOpen(open: boolean) {
  return invoke<AppState>('set_requests_open', { open })
}

export async function blockTrack(id: string | null, title: string, artist: string) {
  return invoke<AppState>('block_track', { id, title, artist })
}

export async function unblockTrack(index: number) {
  return invoke<AppState>('unblock_track', { index })
}

export async function blockArtist(artist: string) {
  return invoke<AppState>('block_artist', { artist })
}

export async function unblockArtist(artist: string) {
  return invoke<AppState>('unblock_artist', { artist })
}

export async function getHistory(search?: string, origin?: RequestOrigin | null, limit = 150) {
  return invoke<HistoryEntry[]>('get_history', { search: search || null, origin: origin || null, limit })
}

export async function getRanking(year?: number | null, month?: number | null, limit = 30) {
  return invoke<RankingRow[]>('get_ranking', { year: year ?? null, month: month ?? null, limit })
}

export async function getRetrospective(kind: 'monthly' | 'annual', year: number, month?: number | null) {
  return invoke<RetrospectiveReport>('get_retrospective', { kind, year, month: month ?? null })
}

export async function setRetrospectiveOverlay(
  visible: boolean,
  kind: 'monthly' | 'annual',
  year: number,
  month?: number | null,
) {
  return invoke<AppState>('set_retrospective_overlay', {
    visible,
    kind,
    year,
    month: month ?? null,
  })
}

export async function fetchArtworkDataUrl(url: string) {
  return invoke<string | null>('fetch_artwork_data_url', { url })
}

export async function saveRetrospectivePng(
  year: number,
  month: number | null,
  pngDataUrl: string,
) {
  return invoke<string>('save_retrospective_png', { year, month, pngDataUrl })
}

export async function getControlToken() {
  return invoke<string>('get_control_token')
}

export async function regenerateControlToken() {
  return invoke<string>('regenerate_control_token')
}

export async function bindAppEvents(handlers: {
  onStateChanged: (payload: AppState) => void
  onLogAppended: (entry: LogEntry) => void
}) {
  const unlisteners = await Promise.all([
    listen<AppState>(appEvents.stateChanged, (event) => handlers.onStateChanged(event.payload)),
    listen<LogEntry>(appEvents.logAppended, (event) => handlers.onLogAppended(event.payload)),
    listen(appEvents.probeSnapshot, () => undefined),
  ])

  return () => {
    for (const unlisten of unlisteners) {
      unlisten()
    }
  }
}
