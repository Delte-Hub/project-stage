import { useCallback, useEffect, useRef, useState } from 'react'
import { APP_NAME, DEFAULT_CHANNEL, DEFAULT_REQUEST_COMMAND } from './branding'
import {
  approvePaidRequest as approvePaidRequestCommand,
  approveRequest,
  beginTwitchSignIn,
  bindAppEvents,
  blockArtist as blockArtistCommand,
  blockTrack as blockTrackCommand,
  bootstrapApp,
  cancelTwitchSignIn,
  checkForUpdates as checkForUpdatesCommand,
  clearQueue,
  connectBot,
  dismissAlert as dismissAlertCommand,
  dismissPaidRequest as dismissPaidRequestCommand,
  dispatchNextRequest,
  disconnectBot,
  enqueueManualRequest,
  exportDiagnostics,
  getControlToken as getControlTokenCommand,
  importLegacyState,
  installUpdate as installUpdateCommand,
  listenSetOffset,
  listenStart,
  listenStop,
  openOverlayPreview as openOverlayPreviewCommand,
  openTwitchSignInPage,
  playerControl as playerControlCommand,
  regenerateControlToken as regenerateControlTokenCommand,
  removeRequest,
  reportProblem as reportProblemCommand,
  revealDataFolder,
  savePixggWidgetUrl as savePixggWidgetUrlCommand,
  saveSettings,
  searchAppleMusic,
  sendRequestToManualReview,
  setRequestsOpen as setRequestsOpenCommand,
  showPlayer as showPlayerCommand,
  signOutTwitch,
  unblockArtist as unblockArtistCommand,
  unblockTrack as unblockTrackCommand,
  type PlayerOp,
} from './tauri'
import type {
  AppSettings,
  AppState,
  AuthSlot,
  CommandResult,
  LogEntry,
  QueueItem,
  SearchResult,
  TrackMatch,
  ViewKey,
} from './types'
import { buildDebugSummary } from './utils'

const MAX_VISIBLE_LOGS = 80
const AUTOSAVE_DELAY_MS = 700

function withStableLogs(current: AppState | null, next: AppState): AppState {
  if (
    current &&
    current.logs.length === next.logs.length &&
    current.logs[0]?.id === next.logs[0]?.id
  ) {
    return { ...next, logs: current.logs }
  }
  return next
}

const defaultSettings: AppSettings = {
  twitch: {
    channel: DEFAULT_CHANNEL,
    botUsername: '',
    oauthToken: '',
    requestCommand: DEFAULT_REQUEST_COMMAND,
    clientIdOverride: '',
    autoConnect: false,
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
  player: {
    autoQueue: true,
    audioOutputDevice: '',
    mediaKeys: true,
  },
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
  channelPoints: {
    enabled: false,
    title: 'Pedir música',
    cost: 500,
    pointsOnly: false,
  },
  moderation: {
    blockExplicit: false,
    blockedArtists: [],
    blockedTracks: [],
  },
  paid: {
    pixggEnabled: true,
    minPixBrl: 5.0,
    bitsEnabled: true,
    minBits: 100,
  },
}

export type SaveStatus = 'idle' | 'pending' | 'saving' | 'saved' | 'error'

function errorMessage(error: unknown) {
  if (typeof error === 'string' && error) {
    return error
  }
  return error instanceof Error ? error.message : 'A ação falhou.'
}

export function useAppStore() {
  const [state, setState] = useState<AppState | null>(null)
  const [settingsDraft, setSettingsDraft] = useState<AppSettings>(defaultSettings)
  const [view, setView] = useState<ViewKey>('desk')
  const [manualUser, setManualUser] = useState('')
  const [manualQuery, setManualQuery] = useState('')
  const [reviewId, setReviewId] = useState<string | null>(null)
  const [searchQuery, setSearchQuery] = useState('')
  const [searchResults, setSearchResults] = useState<SearchResult | null>(null)
  const [notice, setNotice] = useState(`Iniciando ${APP_NAME}...`)
  const [updateError, setUpdateError] = useState<string | null>(null)
  const [busyAction, setBusyAction] = useState<string | null>(null)
  const [saveStatus, setSaveStatus] = useState<SaveStatus>('idle')
  const hydratedDraft = useRef(false)
  const refreshPromise = useRef<Promise<AppState> | null>(null)
  const draftRevision = useRef(0)
  const savedRevision = useRef(0)

  // Background `stateChanged` updates NEVER clobber settingsDraft once hydrated.
  const syncState = useCallback((nextState: AppState) => {
    setState((current) => withStableLogs(current, nextState))
    if (!hydratedDraft.current) {
      setSettingsDraft(nextState.settings)
      hydratedDraft.current = true
    } else if (draftRevision.current === savedRevision.current) {
      // Only sync backend-driven fields (like blocked lists or requestsOpen toggle from Dock/StreamDeck)
      // when there are zero pending user edits in the form.
      setSettingsDraft((current) => ({
        ...current,
        requestLimits: {
          ...current.requestLimits,
          requestsOpen: nextState.settings.requestLimits.requestsOpen,
        },
        moderation: nextState.settings.moderation,
      }))
    }
  }, [])

  const appendLog = useCallback((entry: LogEntry) => {
    setState((current) =>
      current
        ? {
            ...current,
            logs: [entry, ...current.logs.filter((existing) => existing.id !== entry.id)].slice(
              0,
              MAX_VISIBLE_LOGS,
            ),
          }
        : current,
    )
  }, [])

  const refreshState = useCallback(
    async (silent = false) => {
      if (refreshPromise.current) {
        return refreshPromise.current
      }

      refreshPromise.current = (async () => {
        const nextState = await bootstrapApp()
        syncState(nextState)
        if (!silent) {
          setNotice(nextState.storage.warning ?? 'Pronto.')
        }
        return nextState
      })()

      try {
        return await refreshPromise.current
      } finally {
        refreshPromise.current = null
      }
    },
    [syncState],
  )

  useEffect(() => {
    let cancelled = false
    let unsubscribe: () => void = () => {}
    const refreshSilently = () => {
      void refreshState(true).catch(() => undefined)
    }
    const handleVisibilityChange = () => {
      if (document.visibilityState === 'visible') {
        refreshSilently()
      }
    }

    window.addEventListener('focus', refreshSilently)
    document.addEventListener('visibilitychange', handleVisibilityChange)

    void refreshState()
      .then(() => bindAppEvents({ onStateChanged: syncState, onLogAppended: appendLog }))
      .then((unlisten) => {
        if (cancelled) {
          unlisten()
        } else {
          unsubscribe = unlisten
        }
      })
      .catch((error) => {
        if (!cancelled) {
          setNotice(errorMessage(error))
        }
      })

    return () => {
      cancelled = true
      unsubscribe()
      window.removeEventListener('focus', refreshSilently)
      document.removeEventListener('visibilitychange', handleVisibilityChange)
    }
  }, [appendLog, refreshState, syncState])

  const queue = state?.queue ?? []
  const needsAttention = state?.needsAttention ?? []
  const featuredRequest = queue[0] ?? null
  const reviewRequest =
    needsAttention.find((item) => item.id === reviewId) ??
    queue.find((item) => item.id === reviewId) ??
    null

  useEffect(() => {
    if (
      reviewId &&
      state &&
      !state.needsAttention.some((item) => item.id === reviewId) &&
      !state.queue.some((item) => item.id === reviewId)
    ) {
      setReviewId(null)
      setSearchResults(null)
    }
  }, [reviewId, state])

  const applyResultNotice = (result: CommandResult) => {
    if (result.message) {
      setNotice(result.message)
    }
  }

  const runAction = async <T,>(actionName: string, work: () => Promise<T>) => {
    setBusyAction(actionName)
    try {
      return await work()
    } catch (error) {
      console.error(error)
      setNotice(errorMessage(error))
      return undefined
    } finally {
      setBusyAction(null)
    }
  }

  const adoptState = (nextState: AppState) => {
    setState(nextState)
    if (draftRevision.current === savedRevision.current) {
      setSettingsDraft(nextState.settings)
    }
    hydratedDraft.current = true
  }

  // --- Settings (shielded draft + autosave + explicit saveNow) --------------

  const updateDraft = <K extends keyof AppSettings>(section: K, patch: Partial<AppSettings[K]>) => {
    draftRevision.current += 1
    setSaveStatus('pending')
    setSettingsDraft((current) => ({
      ...current,
      [section]: {
        ...current[section],
        ...patch,
      },
    }))
  }

  const saveNow = useCallback(async (draft: AppSettings) => {
    const revision = draftRevision.current
    setSaveStatus('saving')
    try {
      const nextState = await saveSettings(draft)
      savedRevision.current = Math.max(savedRevision.current, revision)
      setState((current) => withStableLogs(current, nextState))
      if (draftRevision.current === revision) {
        setSettingsDraft(nextState.settings)
        setSaveStatus('saved')
      }
      setNotice('Ajustes salvos.')
      return nextState
    } catch (error) {
      setSaveStatus('error')
      setNotice(errorMessage(error))
      return undefined
    }
  }, [])

  const flushSettings = () => saveNow(settingsDraft)

  useEffect(() => {
    if (draftRevision.current === savedRevision.current || saveStatus !== 'pending') {
      return
    }
    const timer = window.setTimeout(() => {
      void saveNow(settingsDraft)
    }, AUTOSAVE_DELAY_MS)
    return () => window.clearTimeout(timer)
  }, [saveNow, saveStatus, settingsDraft])

  const saveSetting = async <K extends keyof AppSettings>(
    section: K,
    patch: Partial<AppSettings[K]>,
    message: string,
  ) => {
    setSettingsDraft((current) => ({ ...current, [section]: { ...current[section], ...patch } }))
    const nextState = await runAction(`save-${section}`, () => saveSettings({ [section]: patch }))
    if (nextState) {
      adoptState(nextState)
      setNotice(message)
    }
  }

  const setAutoQueueEnabled = (enabled: boolean) =>
    saveSetting('player', { autoQueue: enabled }, enabled ? 'Envio automático ativado.' : 'Envio automático pausado.')

  const setAudioOutputDevice = (deviceId: string) =>
    saveSetting(
      'player',
      { audioOutputDevice: deviceId },
      deviceId ? 'Áudio direcionado ao dispositivo escolhido.' : 'Áudio direcionado à saída padrão do Windows.',
    )

  const setMediaKeysEnabled = (enabled: boolean) =>
    saveSetting(
      'player',
      { mediaKeys: enabled },
      enabled ? `Teclas de mídia controlam o ${APP_NAME} com música carregada.` : 'Teclas de mídia liberadas para outros apps.',
    )

  // --- Paid Requests & PixGG ------------------------------------------------

  const savePixggUrl = async (url: string) => {
    const nextState = await runAction('save-pixgg-url', () => savePixggWidgetUrlCommand(url))
    if (nextState) {
      adoptState(nextState)
      setNotice(url.trim() ? 'URL do widget PixGG salva com segurança.' : 'URL do widget PixGG removida.')
      return true
    }
    return false
  }

  const approvePaid = async (id: string) => {
    const nextState = await runAction('approve-paid', () => approvePaidRequestCommand(id))
    if (nextState) {
      adoptState(nextState)
      setNotice('Pedido pago adicionado furando a fila.')
    }
  }

  const dismissPaid = async (id: string) => {
    const nextState = await runAction('dismiss-paid', () => dismissPaidRequestCommand(id))
    if (nextState) {
      adoptState(nextState)
      setNotice('Pedido pago dispensado.')
    }
  }

  // --- Moderation & Open/Close ----------------------------------------------

  const toggleRequestsOpen = async (open: boolean) => {
    const nextState = await runAction('toggle-requests', () => setRequestsOpenCommand(open))
    if (nextState) {
      adoptState(nextState)
      setNotice(open ? 'Pedidos abertos no chat.' : 'Pedidos fechados no chat.')
    }
  }

  const blockTrack = async (id: string | null, title: string, artist: string) => {
    const nextState = await runAction('block-track', () => blockTrackCommand(id, title, artist))
    if (nextState) {
      adoptState(nextState)
      setNotice(`Música bloqueada: ${title}.`)
    }
  }

  const unblockTrack = async (index: number) => {
    const nextState = await runAction('unblock-track', () => unblockTrackCommand(index))
    if (nextState) {
      adoptState(nextState)
      setNotice('Música desbloqueada.')
    }
  }

  const blockArtist = async (artist: string) => {
    const nextState = await runAction('block-artist', () => blockArtistCommand(artist))
    if (nextState) {
      adoptState(nextState)
      setNotice(`Artista bloqueado: ${artist}.`)
    }
  }

  const unblockArtist = async (artist: string) => {
    const nextState = await runAction('unblock-artist', () => unblockArtistCommand(artist))
    if (nextState) {
      adoptState(nextState)
      setNotice(`Artista desbloqueado: ${artist}.`)
    }
  }

  // --- Twitch ---------------------------------------------------------------

  const startBot = async () => {
    if (draftRevision.current !== savedRevision.current) {
      const saved = await saveNow(settingsDraft)
      if (!saved) {
        return
      }
    }
    const nextState = await runAction('connect-bot', connectBot)
    if (nextState) {
      adoptState(nextState)
      setNotice(nextState.botStatus.detail || 'Conectando ao chat da Twitch...')
    }
  }

  const stopBot = async () => {
    const nextState = await runAction('disconnect-bot', disconnectBot)
    if (nextState) {
      adoptState(nextState)
      setNotice('Chat desconectado.')
    }
  }

  const startTwitchSignIn = async (slot: AuthSlot) => {
    if (draftRevision.current !== savedRevision.current) {
      await saveNow(settingsDraft)
    }
    const nextState = await runAction('twitch-sign-in', () => beginTwitchSignIn(slot))
    if (nextState) {
      adoptState(nextState)
      setNotice('Digite o código exibido em twitch.tv/activate para concluir o login.')
      const opened = await openTwitchSignInPage().catch(() => null)
      if (opened && !opened.ok) {
        setNotice(opened.message)
      }
    }
  }

  const reopenTwitchSignInPage = async () => {
    const result = await runAction('twitch-open-page', openTwitchSignInPage)
    if (result) {
      applyResultNotice(result)
    }
  }

  const abortTwitchSignIn = async () => {
    const nextState = await runAction('twitch-cancel-sign-in', cancelTwitchSignIn)
    if (nextState) {
      adoptState(nextState)
      setNotice('Login cancelado.')
    }
  }

  const signOutOfTwitch = async (slot: AuthSlot) => {
    const nextState = await runAction('twitch-sign-out', () => signOutTwitch(slot))
    if (nextState) {
      adoptState(nextState)
      setNotice('Conta da Twitch desconectada.')
    }
  }

  // --- Queue ----------------------------------------------------------------

  const submitManualRequest = async () => {
    const query = manualQuery.trim()
    if (!query) {
      setNotice('Digite o nome da música ou cole um link primeiro.')
      return
    }

    const result = await runAction('manual-request', () =>
      enqueueManualRequest({
        requestedBy: manualUser.trim().replace(/^@/, '') || 'streamer',
        query,
      }),
    )

    if (result) {
      applyResultNotice(result)
      if (result.ok) {
        setManualQuery('')
        setManualUser('')
        await refreshState(true)
      }
    }
  }

  const removeQueueItem = async (id: string) => {
    const nextState = await runAction('remove-request', () => removeRequest(id))
    if (nextState) {
      adoptState(nextState)
      setNotice('Pedido removido.')
    }
  }

  const removeQueueItemRef = useRef(removeQueueItem)
  removeQueueItemRef.current = removeQueueItem
  const removeQueueItemById = useCallback((id: string) => {
    void removeQueueItemRef.current(id)
  }, [])

  const wipeQueue = async () => {
    const nextState = await runAction('clear-queue', clearQueue)
    if (nextState) {
      adoptState(nextState)
      setNotice('Fila limpa.')
    }
  }

  const searchFor = async (query: string) => {
    const trimmed = query.trim()
    if (!trimmed) {
      setSearchResults(null)
      return
    }
    const result = await runAction('search-apple-music', () => searchAppleMusic(trimmed))
    if (result) {
      setSearchResults(result)
      setNotice(
        result.matches.length
          ? `${result.matches.length} resultado(s) encontrado(s) no Apple Music.`
          : 'Nenhuma faixa encontrada no Apple Music. Tente outros termos.',
      )
    }
  }

  const startReview = (item: QueueItem) => {
    setReviewId(item.id)
    setSearchQuery(item.query)
    setSearchResults(null)
    void searchFor(item.query)
  }

  const queueRef = useRef(queue)
  queueRef.current = queue
  const needsAttentionRef = useRef(needsAttention)
  needsAttentionRef.current = needsAttention
  const startReviewRef = useRef(startReview)
  startReviewRef.current = startReview
  const reviewRequestById = useCallback((id: string) => {
    const item =
      needsAttentionRef.current.find((candidate) => candidate.id === id) ??
      queueRef.current.find((candidate) => candidate.id === id)
    if (item) {
      startReviewRef.current(item)
    }
  }, [])

  const closeReview = () => {
    setReviewId(null)
    setSearchResults(null)
  }

  const approveReviewedRequest = async (track: TrackMatch) => {
    const nextState = await runAction('approve-request', () =>
      approveRequest({ requestId: reviewId, track }),
    )
    if (nextState) {
      adoptState(nextState)
      closeReview()
      setNotice(`Faixa selecionada: "${track.title}".`)
    }
  }

  const approveSuggestion = async (requestId: string, track: TrackMatch) => {
    const nextState = await runAction('approve-request', () =>
      approveRequest({ requestId, track }),
    )
    if (nextState) {
      adoptState(nextState)
      if (reviewId === requestId) {
        closeReview()
      }
      setNotice(`Faixa selecionada: "${track.title}".`)
    }
  }

  const dispatchFeaturedRequest = async () => {
    const nextState = await runAction('dispatch-next', dispatchNextRequest)
    if (nextState) {
      adoptState(nextState)
      setNotice('Próximo pedido enviado ao player.')
    }
  }

  const sendToReview = async (id: string) => {
    const nextState = await runAction('manual-review', () => sendRequestToManualReview(id))
    if (nextState) {
      adoptState(nextState)
      setNotice('Pedido enviado para revisão manual.')
    }
  }

  // --- Player ---------------------------------------------------------------

  const playerControl = async (op: PlayerOp) => {
    const result = await runAction(`player-${op}`, () => playerControlCommand(op))
    if (result && !result.ok) {
      setNotice(result.message)
    }
  }

  const showPlayer = () => {
    void showPlayerCommand()
  }

  // --- Listen together ------------------------------------------------------

  const startListening = async (channel: string, offsetMs: number) => {
    const nextState = await runAction('listen-start', () => listenStart(channel, offsetMs))
    if (nextState) {
      adoptState(nextState)
    }
  }

  const stopListening = async () => {
    const nextState = await runAction('listen-stop', listenStop)
    if (nextState) {
      adoptState(nextState)
    }
  }

  const setListenOffset = async (offsetMs: number) => {
    try {
      adoptState(await listenSetOffset(offsetMs))
    } catch (error) {
      setNotice(errorMessage(error))
    }
  }

  // --- Help, alerts, updates ------------------------------------------------

  const dismissAlert = async (id: string) => {
    const nextState = await runAction('dismiss-alert', () => dismissAlertCommand(id))
    if (nextState) {
      adoptState(nextState)
    }
  }

  const reportProblem = async (alertId?: string) => {
    const result = await runAction('report-problem', reportProblemCommand)
    if (!result) {
      return
    }
    if (!result.ok) {
      setNotice(result.message)
      return
    }
    setNotice(`Relatório salvo em ${result.message}.`)
    if (alertId) {
      await dismissAlert(alertId)
    }
  }

  const copyDebugSummary = async () => {
    if (!state) {
      return
    }
    try {
      await navigator.clipboard.writeText(buildDebugSummary(state))
      setNotice('Resumo de diagnóstico copiado.')
    } catch {
      setNotice('Não consegui acessar a área de transferência.')
    }
  }

  const exportLogsAndState = async () => {
    const result = await runAction('export-diagnostics', exportDiagnostics)
    if (result) {
      applyResultNotice(result)
    }
  }

  const openDataFolder = async () => {
    const result = await runAction('reveal-data-folder', revealDataFolder)
    if (result) {
      applyResultNotice(result)
    }
  }

  const importLegacy = async () => {
    const result = await runAction('import-legacy-state', importLegacyState)
    if (result) {
      applyResultNotice(result)
      hydratedDraft.current = false
      const nextState = await refreshState(true)
      adoptState(nextState)
    }
  }

  const checkForUpdates = async () => {
    setUpdateError(null)
    const nextState = await runAction('check-updates', checkForUpdatesCommand)
    if (nextState) {
      adoptState(nextState)
      setNotice(
        nextState.update
          ? `Nova versão ${nextState.update.version} disponível.`
          : 'Você já está na versão mais recente.',
      )
    }
  }

  const installUpdate = async () => {
    setUpdateError(null)
    setBusyAction('install-update')
    try {
      if (draftRevision.current !== savedRevision.current) {
        await saveNow(settingsDraft)
      }
      const result = await installUpdateCommand()
      if (result) {
        applyResultNotice(result)
        if (!result.ok) {
          setUpdateError(result.message || 'Falha ao instalar atualização.')
        }
      }
      return result
    } catch (error) {
      console.error(error)
      const message = errorMessage(error)
      setNotice(message)
      setUpdateError(message)
      return undefined
    } finally {
      setBusyAction(null)
    }
  }

  const openOverlayPreview = async () => {
    const result = await runAction('open-overlay-preview', openOverlayPreviewCommand)
    if (result) {
      applyResultNotice(result)
    }
  }

  const getControlToken = useCallback(async () => {
    try {
      return await getControlTokenCommand()
    } catch {
      return ''
    }
  }, [])

  const regenerateControlToken = async () => {
    const fresh = await runAction('regen-token', regenerateControlTokenCommand)
    if (fresh) {
      setNotice('Novo token local gerado. Atualize o Dock do OBS e o Stream Deck.')
    }
    return fresh ?? ''
  }

  return {
    state,
    settingsDraft,
    view,
    setView,
    manualUser,
    setManualUser,
    manualQuery,
    setManualQuery,
    reviewId,
    reviewRequest,
    searchQuery,
    setSearchQuery,
    searchResults,
    notice,
    setNotice,
    updateError,
    busyAction,
    saveStatus,
    featuredRequest,
    updateDraft,
    flushSettings,
    setAutoQueueEnabled,
    setAudioOutputDevice,
    setMediaKeysEnabled,
    savePixggUrl,
    approvePaid,
    dismissPaid,
    toggleRequestsOpen,
    blockTrack,
    unblockTrack,
    blockArtist,
    unblockArtist,
    startBot,
    stopBot,
    startTwitchSignIn,
    reopenTwitchSignInPage,
    abortTwitchSignIn,
    signOutOfTwitch,
    submitManualRequest,
    removeQueueItem,
    removeQueueItemById,
    wipeQueue,
    searchFor,
    startReview,
    reviewRequestById,
    closeReview,
    approveReviewedRequest,
    approveSuggestion,
    dispatchFeaturedRequest,
    sendToReview,
    playerControl,
    showPlayer,
    startListening,
    stopListening,
    setListenOffset,
    dismissAlert,
    reportProblem,
    copyDebugSummary,
    exportLogsAndState,
    openDataFolder,
    importLegacy,
    checkForUpdates,
    installUpdate,
    openOverlayPreview,
    getControlToken,
    regenerateControlToken,
  }
}

export type AppStore = ReturnType<typeof useAppStore>
