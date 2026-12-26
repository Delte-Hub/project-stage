// Demo stand-in for the Tauri backend so the UI can be previewed and
// screenshotted in a plain browser with `npm run dev`. Never bundled in production.

import type {
  AppSettings,
  AppState,
  HistoryEntry,
  LogEntry,
  PaidRequest,
  QueueItem,
  QueueTier,
  RankingRow,
  RetrospectiveReport,
  TrackMatch,
} from '../types'

type Handler = (payload: unknown) => void

const scene = new URLSearchParams(window.location.search).get('demo') ?? 'playing'
const now = Date.now()
const ago = (minutes: number) => new Date(now - minutes * 60_000).toISOString()

function track(
  id: string,
  title: string,
  artistName: string,
  albumName: string,
  durationMs: number,
  explicit = false,
): TrackMatch {
  return {
    id,
    title,
    artistName,
    albumName,
    durationMs,
    url: `https://music.apple.com/br/song/${id}`,
    artworkUrl: null,
    explicit,
  }
}

function request(
  id: string,
  requestedBy: string,
  source: string,
  query: string,
  found: TrackMatch | null,
  minutesAgo: number,
  tier: QueueTier = 'normal',
  paidAmountLabel: string | null = null,
): QueueItem {
  return {
    id,
    requestedBy,
    query,
    submittedAt: ago(minutesAgo),
    source,
    tier,
    paidAmountLabel,
    explicitRestricted: false,
    resolution: found ? 'matched' : 'manual-review',
    track: found,
    handoffState: found ? 'pending-match' : 'manual-review',
    resolvedTrackUrl: found?.url ?? null,
    matchConfidence: found ? 0.94 : null,
    requiresManualReview: !found,
  }
}

const settings: AppSettings = {
  twitch: {
    channel: 'delte__',
    botUsername: '',
    oauthToken: '',
    requestCommand: '!sr',
    clientIdOverride: '',
    autoConnect: true,
    announceSongs: false,
    announceInBotChannel: false,
  },
  requestLimits: {
    maxQueueSize: 25,
    maxPerUser: 3,
    maxPerUserSubVip: 6,
    paidExtraSlots: 1,
    requestsOpen: true,
    allowDuplicates: false,
    allowLinks: true,
    maxTrackMinutes: 10,
  },
  appleMusic: {
    storefront: 'br',
    saveToPlaylist: true,
    playlistName: 'Pedidos da Live',
  },
  player: { autoQueue: true, audioOutputDevice: '', mediaKeys: true },
  overlay: {
    enabled: true,
    port: 4747,
    showQueue: true,
    queueCount: 3,
    showHint: true,
    artColors: false,
    showWhilePaused: true,
    popUpSeconds: 0,
  },
  channelPoints: { enabled: true, title: 'Pedir música', cost: 500, pointsOnly: false },
  moderation: {
    blockExplicit: false,
    blockedTracks: [{ id: null, title: 'Baby Shark', artist: 'Pinkfong' }],
    blockedArtists: [],
  },
  paid: {
    minPixBrl: 5,
    minBits: 100,
    pixggEnabled: true,
    bitsEnabled: true,
  },
}

let logId = 0
const log = (minutesAgo: number, message: string, level: LogEntry['level'] = 'info'): LogEntry => ({
  id: `log-${++logId}`,
  level,
  message,
  timestamp: ago(minutesAgo),
})

const nowPlaying = track('1', 'Starboy (feat. Daft Punk)', 'The Weeknd', 'Starboy', 230_000, true)

const paidRequests: PaidRequest[] = [
  {
    id: 'paid-1',
    source: 'pix-gg',
    donorName: 'luna_br',
    amountBrl: 10,
    bits: null,
    rawMessage: 'Valeu pela live! !sr Blinding Lights The Weeknd',
    query: 'Blinding Lights The Weeknd',
    track: track('10', 'Blinding Lights', 'The Weeknd', 'After Hours', 200_000, false),
    blockedReason: null,
    createdAt: ago(2),
  },
  {
    id: 'paid-2',
    source: 'bits',
    donorName: 'kai_dev',
    amountBrl: null,
    bits: 200,
    rawMessage: 'Cheer200 !sr Evidências Chitãozinho & Xororó',
    query: 'Evidências Chitãozinho & Xororó',
    track: track('11', 'Evidências', 'Chitãozinho & Xororó', 'Cowboy do Asfalto', 279_000, false),
    blockedReason: null,
    createdAt: ago(1),
  },
]

const historyEntries: HistoryEntry[] = [
  {
    id: 'h1',
    timestamp: ago(12),
    requestedBy: 'luna_br',
    trackId: '1',
    title: 'Starboy (feat. Daft Punk)',
    artist: 'The Weeknd',
    album: 'Starboy',
    artworkUrl: null,
    origin: 'pix-gg',
    paidAmountLabel: 'R$ 10,00',
  },
  {
    id: 'h2',
    timestamp: ago(8),
    requestedBy: 'rafa_vip',
    trackId: '2',
    title: 'Redbone',
    artist: 'Childish Gambino',
    album: '"Awaken, My Love!"',
    artworkUrl: null,
    origin: 'chat',
    paidAmountLabel: null,
  },
  {
    id: 'h3',
    timestamp: ago(5),
    requestedBy: 'kodakgrain',
    trackId: '3',
    title: 'Dreams',
    artist: 'Fleetwood Mac',
    album: 'Rumours',
    artworkUrl: null,
    origin: 'channel-points',
    paidAmountLabel: null,
  },
  {
    id: 'h4',
    timestamp: ago(3),
    requestedBy: 'kai_dev',
    trackId: '4',
    title: 'HUMBLE.',
    artist: 'Kendrick Lamar',
    album: 'DAMN.',
    artworkUrl: null,
    origin: 'bits',
    paidAmountLabel: '150 Bits',
  },
]

const state: AppState = {
  settings,
  queue: [
    request('q1', 'rafa_vip', 'twitch', 'redbone childish gambino', track('2', 'Redbone', 'Childish Gambino', '"Awaken, My Love!"', 327_000, true), 6, 'sub-vip'),
    request('q2', 'kodakgrain', 'channel-points', 'dreams fleetwood mac', track('3', 'Dreams', 'Fleetwood Mac', 'Rumours', 257_000), 4, 'normal'),
    request('q3', 'mixtape_max', 'twitch', 'september earth wind and fire', track('4', 'September', 'Earth, Wind & Fire', 'The Best of Earth, Wind & Fire, Vol. 1', 215_000), 1, 'normal'),
  ],
  needsAttention: [
    {
      ...request('att-1', 'pedro_live', 'twitch', 'musica rara ao vivo', null, 2, 'normal'),
      handoffNote: 'Não foi possível tocar no Apple Music. Escolha a versão certa ou remova.',
    },
  ],
  paidRequests,
  readyRequest: null,
  logs: [
    log(1, 'Pedido pago via Bits aguardando aprovação: @kai_dev (200 Bits) — Evidências.'),
    log(2, 'Pedido pago via PixGG aguardando aprovação: @luna_br (R$ 10,00) — Blinding Lights.'),
    log(4, 'Pontos do canal (@kodakgrain): Dreams — Fleetwood Mac adicionada à fila.'),
    log(6, 'Sub/VIP (@rafa_vip): Redbone — Childish Gambino adicionada com prioridade.'),
    log(12, 'Bot conectado ao chat de #delte__.'),
  ],
  botStatus: {
    connected: true,
    state: 'connected',
    status: 'Conectado',
    detail: 'Ouvindo #delte__.',
    channel: 'delte__',
    lastEventAt: ago(1),
  },
  probe: {
    source: 'apple-music-web',
    appId: 'Apple Music (player integrado)',
    status: 'Playing',
    title: nowPlaying.title,
    artist: nowPlaying.artistName,
    album: nowPlaying.albumName,
    matchedQueueId: null,
    matched: true,
    confidence: 1,
    explanation: 'Tocando o pedido de @luna_br.',
    lastError: null,
    sessions: [],
    updatedAt: new Date(now).toISOString(),
    outputDevices: [{ id: 'default', label: 'Alto-falantes' }],
    currentOutput: '',
    bitrate: 256,
    artworkUrl: null,
    durationMs: nowPlaying.durationMs,
    positionMs: 98_000,
  },
  diagnostics: { lastExportPath: null, exportCount: 0, lastSummary: '' },
  legacyImport: { available: false, imported: false, sourcePath: null, message: '' },
  storage: { mode: 'portable', dataDir: 'C:\\ProjectStage\\data', warning: null },
  stats: { totalRequests: 3, unresolvedRequests: 0, matchedRequests: 3, connectedSince: ago(12) },
  update: null,
  auth: {
    available: true,
    broadcaster: { login: 'delte__', canManageRewards: true },
    bot: null,
    pending: null,
    error: null,
  },
  channelPoints: { phase: 'live', detail: 'Recebendo pedidos em "Pedir música" (500 pts).' },
  pixgg: {
    configured: true,
    maskedUrl: 'https://pixgg.com/alerts/••••9f2a',
    phase: 'live',
    detail: 'Conectado ao widget PixGG',
  },
  alerts: [],
  nowPlayingRequest: { requestedBy: 'luna_br', source: 'pixgg' },
  listen: { phase: 'off', channel: '', detail: '', offsetMs: 0, title: '', artist: '', requestedBy: null },
  historyCount: historyEntries.length,
}

if (scene === 'empty') {
  state.queue = []
  state.paidRequests = []
  Object.assign(state.probe, { title: '', artist: '', album: '', status: 'Stopped', positionMs: null, durationMs: null })
  state.nowPlayingRequest = null
}
if (scene === 'firstrun') {
  state.auth.broadcaster = null
  state.queue = []
  state.paidRequests = []
  state.botStatus = { ...state.botStatus, connected: false, state: 'disconnected', status: 'Offline', detail: 'Desconectado.', channel: 'delte__' }
  Object.assign(state.probe, { status: 'SignInRequired', title: '' })
}

let demoToken = 'demo_9a7f3c2e1b8d4065f1a9c3e7d2b48016a5c9e1f3b7d20486'

const listeners = new Map<string, Map<number, Handler>>()
let callbackId = 0

function emit(event: string, payload: unknown) {
  for (const handler of listeners.get(event)?.values() ?? []) {
    handler({ event, id: 0, payload })
  }
}

function snapshot() {
  return structuredClone(state)
}

const ok = (message = '') => ({ ok: true, message })

async function invoke(command: string, args: Record<string, unknown> = {}): Promise<unknown> {
  switch (command) {
    case 'plugin:event|listen': {
      const event = args.event as string
      const handler = (window as unknown as Record<string, Handler>)[`_${args.handler}`]
      if (!listeners.has(event)) {
        listeners.set(event, new Map())
      }
      listeners.get(event)!.set(args.handler as number, handler)
      return args.handler
    }
    case 'plugin:event|unlisten':
      return null
    case 'plugin:app|version':
      return '1.0.0'
    case 'save_settings': {
      const payload = args.payload as Partial<AppSettings>
      for (const [section, patch] of Object.entries(payload)) {
        Object.assign(state.settings[section as keyof AppSettings], patch)
      }
      emit('stateChanged', snapshot())
      return snapshot()
    }
    case 'set_requests_open':
      state.settings.requestLimits.requestsOpen = Boolean(args.open)
      emit('stateChanged', snapshot())
      return snapshot()
    case 'approve_paid_request': {
      const idx = state.paidRequests.findIndex((p) => p.id === args.id)
      if (idx >= 0) {
        const [paid] = state.paidRequests.splice(idx, 1)
        const isPix = paid.source === 'pix-gg'
        const amountLabel = isPix ? `R$ ${(paid.amountBrl ?? 0).toFixed(2).replace('.', ',')}` : `${paid.bits ?? 0} Bits`
        state.queue.unshift(
          request(
            `q-${Date.now()}`,
            paid.donorName,
            isPix ? 'pixgg' : 'bits',
            paid.query,
            paid.track,
            0,
            isPix ? 'pix-gg' : 'bits',
            amountLabel,
          ),
        )
      }
      emit('stateChanged', snapshot())
      return snapshot()
    }
    case 'dismiss_paid_request':
      state.paidRequests = state.paidRequests.filter((p) => p.id !== args.id)
      emit('stateChanged', snapshot())
      return snapshot()
    case 'get_control_token':
      return demoToken
    case 'regenerate_control_token':
      demoToken = `demo_${Math.random().toString(16).slice(2)}${Math.random().toString(16).slice(2)}`
      return demoToken
    case 'get_history':
      return historyEntries
    case 'get_ranking': {
      const ranking: RankingRow[] = [
        { requester: 'luna_br', count: 14, lastRequestedAt: ago(12) },
        { requester: 'rafa_vip', count: 11, lastRequestedAt: ago(8) },
        { requester: 'kai_dev', count: 9, lastRequestedAt: ago(3) },
        { requester: 'kodakgrain', count: 6, lastRequestedAt: ago(5) },
      ]
      return ranking
    }
    case 'get_retrospective': {
      const kind = String(args.kind ?? 'monthly')
      const year = Number(args.year ?? 2026)
      const month = args.month ? Number(args.month) : 12
      const report: RetrospectiveReport = {
        kind,
        year,
        month: kind === 'monthly' ? month : null,
        periodLabel: kind === 'annual' ? `Ano ${year}` : `${String(month).padStart(2, '0')}/${year}`,
        totalRequests: 42,
        uniqueRequesters: 18,
        uniqueTracks: 31,
        origins: { chat: 21, channelPoints: 9, pixgg: 7, bits: 5 },
        topTracks: [
          { label: 'Starboy (feat. Daft Punk)', secondary: 'The Weeknd', count: 6 },
          { label: 'Redbone', secondary: 'Childish Gambino', count: 5 },
          { label: 'Evidências', secondary: 'Chitãozinho & Xororó', count: 4 },
        ],
        topArtists: [
          { label: 'The Weeknd', secondary: '', count: 9 },
          { label: 'Childish Gambino', secondary: '', count: 5 },
          { label: 'Fleetwood Mac', secondary: '', count: 4 },
        ],
        topRequesters: [
          { label: 'luna_br', secondary: '', count: 14 },
          { label: 'rafa_vip', secondary: '', count: 11 },
          { label: 'kai_dev', secondary: '', count: 9 },
        ],
        availableYears: [2026],
        availableMonths: ['2026-12', '2026-11'],
      }
      return report
    }
    case 'block_track':
      state.settings.moderation.blockedTracks.push({
        id: (args.id as string | null) ?? null,
        title: String(args.title ?? ''),
        artist: String(args.artist ?? ''),
      })
      emit('stateChanged', snapshot())
      return snapshot()
    case 'unblock_track':
      state.settings.moderation.blockedTracks = state.settings.moderation.blockedTracks.filter(
        (t) => t.title.toLowerCase() !== String(args.title ?? '').toLowerCase(),
      )
      emit('stateChanged', snapshot())
      return snapshot()
    case 'block_artist':
      if (!state.settings.moderation.blockedArtists.includes(String(args.artist))) {
        state.settings.moderation.blockedArtists.push(String(args.artist))
      }
      emit('stateChanged', snapshot())
      return snapshot()
    case 'unblock_artist':
      state.settings.moderation.blockedArtists = state.settings.moderation.blockedArtists.filter((a) => a !== args.artist)
      emit('stateChanged', snapshot())
      return snapshot()
    case 'player_control':
      if (args.op === 'togglePlayPause') {
        state.probe.status = state.probe.status === 'Playing' ? 'Paused' : 'Playing'
        state.probe.updatedAt = new Date().toISOString()
        emit('stateChanged', snapshot())
      }
      return ok()
    case 'remove_request':
      state.queue = state.queue.filter((item) => item.id !== args.id)
      state.needsAttention = state.needsAttention.filter((item) => item.id !== args.id)
      emit('stateChanged', snapshot())
      return snapshot()
    case 'approve_request': {
      const payload = args.payload as { requestId?: string | null; track?: TrackMatch | null }
      const idx = state.needsAttention.findIndex((i) => i.id === payload.requestId)
      if (idx >= 0 && payload.track) {
        const [item] = state.needsAttention.splice(idx, 1)
        state.queue.push({
          ...item,
          track: payload.track,
          resolution: 'matched',
          requiresManualReview: false,
          handoffState: 'ready-to-send',
        })
      }
      emit('stateChanged', snapshot())
      return snapshot()
    }
    case 'clear_queue':
      state.queue = []
      emit('stateChanged', snapshot())
      return snapshot()
    case 'dismiss_alert':
      state.alerts = state.alerts.filter((alert) => alert.id !== args.id)
      emit('stateChanged', snapshot())
      return snapshot()
    case 'search_apple_music':
      return { query: args.query, matches: [track('9', 'Glory Box', 'Portishead', 'Dummy', 305_000)] }
    case 'save_pixgg_widget_url':
      state.pixgg = {
        configured: Boolean(args.url),
        maskedUrl: args.url ? 'https://pixgg.com/alerts/••••demo' : '',
        phase: args.url ? 'live' : 'off',
        detail: args.url ? 'Conectado ao widget PixGG' : 'Não configurado',
      }
      emit('stateChanged', snapshot())
      return snapshot()
    default:
      return snapshot()
  }
}

export async function install() {
  const globals = window as unknown as Record<string, unknown>
  globals.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => undefined }
  globals.__TAURI_INTERNALS__ = {
    invoke,
    transformCallback: (callback: Handler) => {
      const id = ++callbackId
      ;(window as unknown as Record<string, Handler>)[`_${id}`] = callback
      return id
    },
    unregisterCallback: () => undefined,
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main', windowLabel: 'main' } },
  }
}
