export type ResolutionStatus = 'matched' | 'manual-review'
export type LogLevel = 'info' | 'warn' | 'error' | 'debug'
export type StorageMode = 'portable' | 'fallback'
export type BotConnectionState = 'disconnected' | 'connecting' | 'connected' | 'error'
export type QueueTier = 'normal' | 'sub-vip' | 'bits' | 'pix-gg'
export type PaidRequestSource = 'pix-gg' | 'bits'
export type RequestOrigin = 'chat' | 'channel-points' | 'pix-gg' | 'bits'
export type QueueHandoffState =
  | 'pending-match'
  | 'ready-to-send'
  | 'sent-to-player'
  | 'confirmed-playing'
  | 'manual-review'
  | 'failed-dispatch'
export type ViewKey = 'desk' | 'setup' | 'overlay' | 'history' | 'activity' | 'help' | 'listen'

export type TrackMatch = {
  id: string
  title: string
  artistName: string
  albumName: string
  durationMs: number | null
  url: string
  artworkUrl?: string | null
  explicit?: boolean
  isCleaned?: boolean
}

export type QueueItem = {
  id: string
  requestedBy: string
  query: string
  submittedAt: string
  source: string
  tier: QueueTier
  paidAmountLabel?: string | null
  explicitRestricted?: boolean
  resolution: ResolutionStatus
  track: TrackMatch | null
  suggestions?: TrackMatch[]
  pendingRedemption?: {
    broadcasterId: string
    rewardId: string
    redemptionId: string
    userLogin: string
  } | null
  handoffState: QueueHandoffState
  resolvedTrackUrl: string | null
  matchConfidence: number | null
  requiresManualReview: boolean
  handoffNote?: string | null
  handoffUpdatedAt?: string | null
  dispatchedAt?: string | null
}

export type BlockedTrack = {
  id?: string | null
  title: string
  artist: string
}

export type PaidRequest = {
  id: string
  source: PaidRequestSource | null
  donorName: string
  amountBrl?: number | null
  bits?: number | null
  rawMessage: string
  query: string
  track: TrackMatch | null
  blockedReason?: string | null
  createdAt: string
}

export type PixggStatus = {
  configured: boolean
  maskedUrl: string
  phase: 'off' | 'connecting' | 'live' | 'error' | string
  detail: string
}

export type HistoryEntry = {
  id: string
  timestamp: string
  requestedBy: string
  trackId: string
  title: string
  artist: string
  album: string
  artworkUrl?: string | null
  origin?: RequestOrigin | null
  paidAmountLabel?: string | null
}

export type RankingRow = {
  requester: string
  count: number
  lastRequestedAt: string
}

export type RetrospectiveItem = {
  label: string
  secondary: string
  count: number
  artworkUrl?: string | null
}

export type OriginBreakdown = {
  chat: number
  channelPoints: number
  pixgg: number
  bits: number
}

export type RetrospectiveReport = {
  kind: 'monthly' | 'annual' | string
  year: number
  month: number | null
  periodLabel: string
  totalRequests: number
  uniqueRequesters: number
  uniqueTracks: number
  origins: OriginBreakdown
  topTracks: RetrospectiveItem[]
  topArtists: RetrospectiveItem[]
  topRequesters: RetrospectiveItem[]
  availableYears: number[]
  availableMonths: string[]
}

export type AppSettings = {
  twitch: {
    channel: string
    botUsername: string
    oauthToken: string
    requestCommand: string
    clientIdOverride: string
    autoConnect: boolean
    announceSongs: boolean
    announceInBotChannel: boolean
  }
  requestLimits: {
    maxQueueSize: number
    maxPerUser: number
    maxPerUserSubVip: number
    paidExtraSlots: number
    requestsOpen: boolean
    allowDuplicates: boolean
    allowLinks: boolean
    maxTrackMinutes: number
  }
  appleMusic: {
    storefront: string
    saveToPlaylist: boolean
    playlistName: string
  }
  player: {
    autoQueue: boolean
    audioOutputDevice: string
    mediaKeys: boolean
  }
  overlay: {
    enabled: boolean
    port: number
    showQueue: boolean
    queueCount: number
    showHint: boolean
    artColors: boolean
    showWhilePaused: boolean
    popUpSeconds: number
  }
  channelPoints: {
    enabled: boolean
    title: string
    cost: number
    pointsOnly: boolean
  }
  moderation: {
    blockExplicit: boolean
    blockedArtists: string[]
    blockedTracks: BlockedTrack[]
  }
  paid: {
    pixggEnabled: boolean
    minPixBrl: number
    bitsEnabled: boolean
    minBits: number
  }
}

export type ChannelPointsStatus = {
  phase: 'off' | 'starting' | 'live' | 'error'
  detail: string
}

export type AudioOutputDevice = {
  id: string
  label: string
}

export type BotStatus = {
  connected: boolean
  state: BotConnectionState
  status: string
  detail: string
  channel: string
  lastEventAt: string | null
}

export type LogEntry = {
  id: string
  level: LogLevel
  message: string
  timestamp: string
}

export type ProbeSession = {
  appId: string
  status: string
  title: string
  artist: string
  album: string
}

export type ProbeSnapshot = {
  source: string
  appId: string
  status: string
  title: string
  artist: string
  album: string
  matchedQueueId: string | null
  matched: boolean
  confidence: number
  explanation: string
  lastError: string | null
  sessions: ProbeSession[]
  updatedAt: string | null
  outputDevices: AudioOutputDevice[]
  currentOutput: string
  bitrate: number | null
  artworkUrl?: string | null
  durationMs?: number | null
  positionMs?: number | null
  catalogId?: string | null
}

export type DiagnosticsSnapshot = {
  lastExportPath: string | null
  exportCount: number
  lastSummary: string
}

export type LegacyImportStatus = {
  available: boolean
  imported: boolean
  sourcePath: string | null
  message: string
}

export type StorageInfo = {
  mode: StorageMode
  dataDir: string
  warning: string | null
}

export type AppStats = {
  totalRequests: number
  unresolvedRequests: number
  matchedRequests: number
  connectedSince: string | null
}

export type UpdateInfo = {
  version: string
  releaseUrl: string
  assetUrl: string
  rolledBack?: boolean
}

export type AlertAction = { kind: 'reportProblem' } | { kind: 'openUrl'; label: string; url: string }

export type Alert = {
  id: string
  tone: 'info' | 'warn' | 'error'
  title: string
  detail: string
  action: AlertAction | null
}

export type NowPlayingRequest = {
  requestedBy: string
  source: string
  tier?: QueueTier
  paidAmountLabel?: string | null
}

export type AuthSlot = 'bot' | 'broadcaster'

export type SignedInAccount = {
  login: string
  canManageRewards: boolean
}

export type PendingSignIn = {
  slot: AuthSlot
  userCode: string
  verificationUri: string
  expiresAt: number
}

export type AuthSummary = {
  available: boolean
  bot: SignedInAccount | null
  broadcaster: SignedInAccount | null
  pending: PendingSignIn | null
  error: string | null
}

export type AppState = {
  settings: AppSettings
  queue: QueueItem[]
  needsAttention: QueueItem[]
  paidRequests: PaidRequest[]
  readyRequest: QueueItem | null
  logs: LogEntry[]
  botStatus: BotStatus
  probe: ProbeSnapshot
  diagnostics: DiagnosticsSnapshot
  legacyImport: LegacyImportStatus
  storage: StorageInfo
  stats: AppStats
  update?: UpdateInfo | null
  auth: AuthSummary
  channelPoints: ChannelPointsStatus
  pixgg: PixggStatus
  alerts: Alert[]
  nowPlayingRequest: NowPlayingRequest | null
  listen: ListenStatus
  historyCount: number
  retrospectiveOverlayVisible?: boolean
}

export type ListenStatus = {
  phase: 'off' | 'connecting' | 'waiting' | 'playing' | 'error'
  channel: string
  detail: string
  offsetMs: number
  title: string
  artist: string
  requestedBy: string | null
}

export type ManualRequestPayload = {
  requestedBy: string
  query: string
}

export type SaveSettingsPayload = {
  twitch?: Partial<AppSettings['twitch']>
  requestLimits?: Partial<AppSettings['requestLimits']>
  appleMusic?: Partial<AppSettings['appleMusic']>
  player?: Partial<AppSettings['player']>
  overlay?: Partial<AppSettings['overlay']>
  channelPoints?: Partial<AppSettings['channelPoints']>
  moderation?: Partial<AppSettings['moderation']>
  paid?: Partial<AppSettings['paid']>
}

export type CommandResult = {
  ok: boolean
  message: string
}

export type SearchResult = {
  query: string
  matches: TrackMatch[]
}

export type ProbeResult = {
  snapshot: ProbeSnapshot
}

export type OpenTrackPayload = {
  requestId?: string | null
  url?: string | null
  query?: string | null
}

export type ApproveRequestPayload = {
  requestId?: string | null
  track?: TrackMatch | null
}
