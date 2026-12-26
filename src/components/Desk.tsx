import { memo, useEffect, useState, type FormEvent } from 'react'
import { activityEntries, cx, formatBrl, formatClock, sourceLabel, tierLabel } from '../format'
import type { AppState, LogEntry, PaidRequest, ProbeSnapshot, QueueItem } from '../types'
import s from '../ui.module.css'
import type { AppStore } from '../useAppStore'
import { playerConnectionState } from '../utils'
import { Art, CloseIcon, NextIcon, PauseIcon, PlayIcon, PreviousIcon, Switch } from './common'

function usePosition(probe: ProbeSnapshot) {
  const playing = probe.status === 'Playing'
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!playing) {
      return
    }
    const timer = window.setInterval(() => setNow(Date.now()), 500)
    return () => window.clearInterval(timer)
  }, [playing])

  if (probe.positionMs === null || probe.positionMs === undefined) {
    return null
  }
  const anchor = probe.updatedAt ? Date.parse(probe.updatedAt) : now
  const elapsed = playing ? Math.max(0, now - anchor) : 0
  return Math.min(probe.positionMs + elapsed, probe.durationMs ?? Number.POSITIVE_INFINITY)
}

function NowPlaying({ store, state }: { store: AppStore; state: AppState }) {
  const probe = state.probe
  const player = playerConnectionState(probe)
  const position = usePosition(probe)
  const requestsOpen = state.settings.requestLimits.requestsOpen

  if (player === 'sign-in-required') {
    return (
      <section className={s.nowPlaying} aria-label="Tocando agora">
        <div className={s.npEmpty}>
          <p className={s.npEmptyTitle}>Entre no Apple Music</p>
          <p className={s.hint}>Abra o player uma vez e faça login na sua conta Apple Music.</p>
          <button type="button" className={cx(s.btn, s.btnPrimary)} onClick={store.showPlayer}>
            Abrir player
          </button>
        </div>
      </section>
    )
  }

  if (!probe.title) {
    const starting = player !== 'connected'
    return (
      <section className={s.nowPlaying} aria-label="Tocando agora">
        <div className={s.npEmpty}>
          <p className={s.npEmptyTitle}>{starting ? 'Iniciando o player…' : 'Nada tocando no momento'}</p>
          <p className={s.hint}>
            {starting
              ? 'O player embarcado do Apple Music está carregando em segundo plano.'
              : 'Os pedidos entram e tocam sozinhos, ou você pode dar play direto no player.'}
          </p>
          <div className={s.controls}>
            {starting ? null : (
              <button type="button" className={s.btn} onClick={store.showPlayer}>
                Abrir player
              </button>
            )}
            <button
              type="button"
              className={cx(s.btn, requestsOpen ? s.btnGhost : s.btnPrimary)}
              onClick={() => void store.toggleRequestsOpen(!requestsOpen)}
            >
              {requestsOpen ? 'Fechar pedidos' : 'Abrir pedidos'}
            </button>
          </div>
        </div>
      </section>
    )
  }

  const playing = probe.status === 'Playing'
  const request = state.nowPlayingRequest
  const duration = probe.durationMs ?? null
  const percent = duration && position !== null ? Math.min(100, (position / duration) * 100) : 0
  const busy = store.busyAction?.startsWith('player-') ?? false

  return (
    <section className={s.nowPlaying} aria-label="Tocando agora">
      <div className={s.sectionHead}>
        <span className={cx(s.label, s.labelAccent)}>Tocando agora</span>
        <button
          type="button"
          className={cx(s.btn, s.btnSmall, requestsOpen ? s.btnGhost : s.btnWarn)}
          onClick={() => void store.toggleRequestsOpen(!requestsOpen)}
        >
          {requestsOpen ? 'Pedidos abertos · Fechar' : 'Pedidos fechados · Abrir'}
        </button>
      </div>
      <div className={s.npRow}>
        <Art url={probe.artworkUrl} title={probe.title} className={s.npArt} />
        <div className={s.npMeta}>
          <h1 className={s.npTitle}>{probe.title}</h1>
          <span className={s.npSub}>{[probe.artist, probe.album].filter(Boolean).join(' · ')}</span>
          {request ? (
            <span className={s.npRequester}>
              Pedido por <span className={s.who}>@{request.requestedBy}</span>
              {request.paidAmountLabel ? (
                <span className={cx(s.chip, s.chipPaid)}>{request.paidAmountLabel}</span>
              ) : request.source === 'channel-points' ? (
                <span className={cx(s.chip, s.chipTwitch)}>Pontos do canal</span>
              ) : request.tier === 'sub-vip' ? (
                <span className={cx(s.chip, s.chipTwitch)}>Sub/VIP</span>
              ) : null}
            </span>
          ) : null}
        </div>
      </div>
      {duration ? (
        <div className={s.progress}>
          <div
            className={s.progressTrack}
            role="progressbar"
            aria-label="Progresso da música"
            aria-valuemin={0}
            aria-valuemax={Math.round(duration / 1000)}
            aria-valuenow={position !== null ? Math.round(position / 1000) : undefined}
          >
            <div className={s.progressFill} style={{ width: `${percent}%` }} />
          </div>
          <div className={s.progressTimes}>
            <span>{formatClock(position)}</span>
            <span>{formatClock(duration)}</span>
          </div>
        </div>
      ) : null}
      <div className={s.controls}>
        <button
          type="button"
          className={s.iconBtn}
          aria-label="Anterior"
          disabled={busy}
          onClick={() => void store.playerControl('previous')}
        >
          <PreviousIcon />
        </button>
        <button
          type="button"
          className={cx(s.iconBtn, s.iconBtnPrimary)}
          aria-label={playing ? 'Pausar' : 'Tocar'}
          disabled={busy}
          onClick={() => void store.playerControl('togglePlayPause')}
        >
          {playing ? <PauseIcon /> : <PlayIcon />}
        </button>
        <button
          type="button"
          className={s.iconBtn}
          aria-label="Pular"
          disabled={busy}
          onClick={() => void store.playerControl('skip')}
        >
          <NextIcon />
        </button>
        {probe.bitrate ? <span className={s.controlsNote}>{probe.bitrate} kbps</span> : null}
      </div>
      <div className={s.controls}>
        <button
          type="button"
          className={cx(s.btn, s.btnSmall, s.btnGhost)}
          title="Bloquear esta música para futuros pedidos"
          onClick={() => void store.blockTrack(probe.catalogId ?? null, probe.title, probe.artist)}
        >
          Bloquear música
        </button>
        {probe.artist ? (
          <button
            type="button"
            className={cx(s.btn, s.btnSmall, s.btnGhost)}
            title="Bloquear este artista para futuros pedidos"
            onClick={() => void store.blockArtist(probe.artist)}
          >
            Bloquear artista
          </button>
        ) : null}
      </div>
    </section>
  )
}

// ---- Paid Requests ("Pedidos pagos") ----------------------------------------

function PaidRequestsPanel({ store, items }: { store: AppStore; items: PaidRequest[] }) {
  if (!items.length) {
    return null
  }
  const busy = store.busyAction === 'approve-paid' || store.busyAction === 'dismiss-paid'

  return (
    <section className={cx(s.section, s.paidPanel)} aria-label="Pedidos pagos">
      <div className={s.sectionHead}>
        <span className={cx(s.label, s.labelAccent)}>
          Pedidos pagos aguardando aprovação ({items.length})
        </span>
        <span className={s.hint}>Clique em Adicionar para furar a fila</span>
      </div>
      <ul className={s.list}>
        {items.map((item) => {
          const isBits = item.source === 'bits'
          const amountText = isBits
            ? `${item.bits ?? 0} bits`
            : `Pix ${formatBrl(item.amountBrl)}`
          const title = item.track?.title ?? `“${item.query}”`
          const artist = item.track?.artistName ?? 'Será revisada ao adicionar'
          return (
            <li key={item.id} className={cx(s.row, s.rowPaid)}>
              <span className={cx(s.chip, s.chipPaid)}>{isBits ? 'Bits' : 'PixGG'}</span>
              <Art url={item.track?.artworkUrl} title={title} className={s.rowArt} />
              <div className={s.rowMain}>
                <div className={s.rowTitle}>{title}</div>
                <div className={cx(s.rowSub, item.blockedReason && s.rowSubWarn)}>
                  {item.blockedReason ? `Aviso: ${item.blockedReason}` : artist}
                </div>
              </div>
              <div className={s.rowWho}>
                <span className={s.rowWhoName}>@{item.donorName}</span>
                <span className={s.rowWhoMeta}>{amountText}</span>
              </div>
              <div className={s.rowActions}>
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, s.btnPrimary)}
                  disabled={busy}
                  onClick={() => void store.approvePaid(item.id)}
                >
                  Adicionar
                </button>
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, s.btnGhost)}
                  disabled={busy}
                  onClick={() => void store.dismissPaid(item.id)}
                >
                  Dispensar
                </button>
              </div>
            </li>
          )
        })}
      </ul>
    </section>
  )
}

// ---- Needs Attention ("Precisa de atenção") ---------------------------------

function NeedsAttentionPanel({ store, items }: { store: AppStore; items: QueueItem[] }) {
  if (!items.length) {
    return null
  }

  return (
    <section className={cx(s.section, s.attentionPanel)} aria-label="Precisa de atenção">
      <div className={s.sectionHead}>
        <span className={cx(s.label, s.statusWarn)}>
          Precisa de atenção ({items.length})
        </span>
        <span className={s.hint}>Fora da fila para não travar — escolha a versão certa ou remova</span>
      </div>
      <ul className={s.list}>
        {items.map((item) => {
          const reviewing = store.reviewId === item.id
          const title = item.track?.title ?? `“${item.query}”`
          const reason =
            item.handoffNote ||
            (item.explicitRestricted
              ? 'Restrita pela conta do Apple Music — escolha outra versão.'
              : 'Não foi possível tocar automaticamente — escolha a versão certa ou remova.')
          return (
            <div key={item.id}>
              <li className={cx(s.row, s.rowReview)}>
                <Art url={item.track?.artworkUrl} title={title} className={s.rowArt} />
                <div className={s.rowMain}>
                  <div className={s.rowTitle}>{title}</div>
                  <div className={cx(s.rowSub, s.rowSubWarn)}>{reason}</div>
                </div>
                <div className={s.rowWho}>
                  <span className={s.rowWhoName}>@{item.requestedBy}</span>
                  <span className={s.rowWhoMeta}>{sourceLabel(item.source)}</span>
                </div>
                <div className={s.rowActions}>
                  <button
                    type="button"
                    className={cx(s.btn, s.btnSmall, s.btnPrimary)}
                    onClick={() => store.reviewRequestById(item.id)}
                  >
                    {reviewing ? 'Escolhendo…' : 'Buscar outra'}
                  </button>
                  <button
                    type="button"
                    className={cx(s.btn, s.btnSmall, s.btnGhost)}
                    onClick={() => store.removeQueueItemById(item.id)}
                  >
                    Remover
                  </button>
                </div>
              </li>
              {item.suggestions && item.suggestions.length > 0 ? (
                <div
                  style={{
                    display: 'flex',
                    flexDirection: 'column',
                    gap: '6px',
                    padding: '6px 12px 10px 44px',
                  }}
                >
                  {item.suggestions.slice(0, 3).map((option) => (
                    <div
                      key={option.id}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        gap: '10px',
                        padding: '6px 10px',
                        borderRadius: '10px',
                        background: 'rgba(11, 15, 29, 0.72)',
                        border: '1px solid rgba(143, 240, 255, 0.25)',
                      }}
                    >
                      <Art url={option.artworkUrl} title={option.title} className={s.rowArt} />
                      <div style={{ flex: 1, minWidth: 0 }}>
                        <div className={s.rowTitle}>{option.title}</div>
                        <div className={s.rowSub}>
                          {[option.artistName, option.albumName].filter(Boolean).join(' · ')}
                        </div>
                      </div>
                      <button
                        type="button"
                        className={cx(s.btn, s.btnSmall, s.btnPrimary)}
                        disabled={store.busyAction === 'approve-request'}
                        onClick={() => void store.approveSuggestion(item.id, option)}
                      >
                        Escolher
                      </button>
                    </div>
                  ))}
                </div>
              ) : null}
              {reviewing ? <ReviewPanel store={store} /> : null}
            </div>
          )
        })}
      </ul>
    </section>
  )
}

// ---- Queue ------------------------------------------------------------------

function needsReview(item: QueueItem) {
  return item.requiresManualReview || !item.track || item.handoffState === 'manual-review'
}

function rowSub(item: QueueItem): { text: string; tone?: 'warn' | 'good' } {
  if (item.explicitRestricted) {
    return {
      text: item.handoffNote || 'Restrição de conteúdo explícito na conta Apple Music — precisa de atenção',
      tone: 'warn',
    }
  }
  if (item.handoffState === 'failed-dispatch') {
    return { text: item.handoffNote || 'Não consegui enviar para o player', tone: 'warn' }
  }
  if (needsReview(item)) {
    return { text: item.handoffNote || 'Precisa de atenção — escolha a faixa ou remova', tone: 'warn' }
  }
  const detail = [item.track?.artistName, item.track?.albumName].filter(Boolean).join(' · ')
  if (item.handoffState === 'sent-to-player') {
    return { text: `Na fila do player · ${detail}`, tone: 'good' }
  }
  return { text: detail }
}

const QueueRow = memo(function QueueRow({
  item,
  position,
  reviewing,
  playNext,
  onReview,
  onRemove,
  onPlayNext,
  onBlockTrack,
  onBlockArtist,
}: {
  item: QueueItem
  position: number
  reviewing: boolean
  playNext: boolean
  onReview: (id: string) => void
  onRemove: (id: string) => void
  onPlayNext: () => void
  onBlockTrack: (item: QueueItem) => void
  onBlockArtist: (artist: string) => void
}) {
  const sub = rowSub(item)
  const review = needsReview(item)
  const title = item.track?.title ?? `“${item.query}”`
  const badge = tierLabel(item.tier)
  return (
    <li className={cx(s.row, (review || reviewing) && s.rowReview)}>
      <span className={s.rowNum}>{position}</span>
      <Art url={item.track?.artworkUrl} title={item.track?.title ?? item.query} className={s.rowArt} />
      <div className={s.rowMain}>
        <div className={s.rowTitle}>
          {title}
          {item.track?.explicit ? <span className={s.explicitTag} title="Faixa explícita">E</span> : null}
          {badge ? (
            <span className={cx(s.chip, (item.tier === 'pix-gg' || item.tier === 'bits') ? s.chipPaid : s.chipTwitch)}>
              {item.paidAmountLabel || badge}
            </span>
          ) : null}
        </div>
        <div className={cx(s.rowSub, sub.tone === 'warn' && s.rowSubWarn, sub.tone === 'good' && s.rowSubGood)}>
          {sub.text}
        </div>
      </div>
      <div className={s.rowWho}>
        <span className={s.rowWhoName}>@{item.requestedBy}</span>
        <span className={s.rowWhoMeta}>
          {sourceLabel(item.source)}
          {item.track?.durationMs ? ` · ${formatClock(item.track.durationMs)}` : ''}
        </span>
      </div>
      <div className={s.rowActions}>
        {playNext ? (
          <button type="button" className={cx(s.btn, s.btnSmall, s.btnPrimary)} onClick={onPlayNext}>
            {item.handoffState === 'failed-dispatch' ? 'Tentar de novo' : 'Tocar próxima'}
          </button>
        ) : null}
        {review && !reviewing ? (
          <button type="button" className={cx(s.btn, s.btnSmall, s.btnWarn)} onClick={() => onReview(item.id)}>
            Revisar
          </button>
        ) : null}
        {item.track ? (
          <button
            type="button"
            className={cx(s.btn, s.btnSmall, s.btnGhost)}
            title="Bloquear música"
            onClick={() => onBlockTrack(item)}
          >
            Bloquear
          </button>
        ) : null}
        {item.track?.artistName ? (
          <button
            type="button"
            className={cx(s.btn, s.btnSmall, s.btnGhost)}
            title={`Bloquear artista ${item.track.artistName}`}
            onClick={() => onBlockArtist(item.track!.artistName)}
          >
            Blq. artista
          </button>
        ) : null}
        <button
          type="button"
          className={s.removeBtn}
          aria-label={`Remover ${title}`}
          onClick={() => onRemove(item.id)}
        >
          <CloseIcon />
        </button>
      </div>
    </li>
  )
})

function ReviewPanel({ store }: { store: AppStore }) {
  const submit = (event: FormEvent) => {
    event.preventDefault()
    void store.searchFor(store.searchQuery)
  }
  const matches = store.searchResults?.matches ?? []
  const searching = store.busyAction === 'search-apple-music'
  return (
    <li className={s.review}>
      <form className={s.reviewSearch} onSubmit={submit}>
        <label className={s.srOnly} htmlFor="review-search">
          Buscar no Apple Music
        </label>
        <input
          id="review-search"
          className={s.input}
          value={store.searchQuery}
          onChange={(event) => store.setSearchQuery(event.target.value)}
          placeholder="Nome da música e artista"
          autoFocus
        />
        <button type="submit" className={s.btn} disabled={searching}>
          {searching ? 'Buscando…' : 'Buscar'}
        </button>
        <button type="button" className={cx(s.btn, s.btnGhost)} onClick={store.closeReview}>
          Fechar
        </button>
      </form>
      {matches.length ? (
        <div className={s.results}>
          {matches.slice(0, 6).map((match) => (
            <button
              key={match.id}
              type="button"
              className={s.result}
              onClick={() => void store.approveReviewedRequest(match)}
            >
              <Art url={match.artworkUrl} title={match.title} className={s.resultArt} />
              <span className={s.rowMain}>
                <span className={s.rowTitle} style={{ display: 'block' }}>
                  {match.title}
                  {match.explicit ? <span className={s.explicitTag}>E</span> : null}
                </span>
                <span className={s.rowSub} style={{ display: 'block' }}>
                  {[match.artistName, match.albumName].filter(Boolean).join(' · ')}
                </span>
              </span>
              <span className={s.rowWhoMeta}>{formatClock(match.durationMs)}</span>
            </button>
          ))}
        </div>
      ) : store.searchResults && !searching ? (
        <p className={s.hint}>Nada encontrado. Tente outro nome de música e artista.</p>
      ) : null}
    </li>
  )
}

export function ActivityList({ entries }: { entries: LogEntry[] }) {
  if (!entries.length) {
    return <p className={s.hint}>Nenhum registro ainda.</p>
  }
  return (
    <ul className={s.activityList}>
      {entries.map((entry) => (
        <li key={entry.id} className={cx(s.activityItem, entry.level === 'warn' && s.activityWarn, entry.level === 'error' && s.activityError)}>
          <span className={s.activityTime}>
            {new Date(entry.timestamp).toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' })}
          </span>
          <span>{entry.message}</span>
        </li>
      ))}
    </ul>
  )
}

export function Desk({ store, state }: { store: AppStore; state: AppState }) {
  const [confirmClear, setConfirmClear] = useState(false)
  const queue = state.queue
  const autoQueue = state.settings.player.autoQueue
  const busy = Boolean(store.busyAction)
  const recent = activityEntries(state.logs, 'requests').slice(0, 8)

  const submitManual = (event: FormEvent) => {
    event.preventDefault()
    void store.submitManualRequest()
  }

  return (
    <div className={s.desk}>
      <NowPlaying store={store} state={state} />

      <section className={s.queue} aria-label="Fila de pedidos">
        <PaidRequestsPanel store={store} items={state.paidRequests} />
        <NeedsAttentionPanel store={store} items={state.needsAttention} />

        <div className={s.queueHeader}>
          <span className={s.label} style={{ flex: 1 }}>
            Fila ({queue.length})
          </span>
          <div className={s.controls}>
            <Switch
              on={autoQueue}
              label="Auto-fila"
              onChange={(checked) => void store.setAutoQueueEnabled(checked)}
            />
            {queue.length > 0 ? (
              confirmClear ? (
                <>
                  <button
                    type="button"
                    className={cx(s.btn, s.btnSmall, s.btnWarn)}
                    onClick={() => {
                      setConfirmClear(false)
                      void store.wipeQueue()
                    }}
                  >
                    Confirmar limpeza
                  </button>
                  <button
                    type="button"
                    className={cx(s.btn, s.btnSmall, s.btnGhost)}
                    onClick={() => setConfirmClear(false)}
                  >
                    Cancelar
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, s.btnGhost)}
                  disabled={busy}
                  onClick={() => setConfirmClear(true)}
                >
                  Limpar fila
                </button>
              )
            ) : null}
          </div>
        </div>

        {queue.length ? (
          <ul className={s.queueList}>
            {queue.map((item, index) => {
              const reviewing = store.reviewId === item.id
              const canPlayNext =
                index === 0 &&
                !needsReview(item) &&
                (item.handoffState === 'pending-match' ||
                  item.handoffState === 'ready-to-send' ||
                  item.handoffState === 'failed-dispatch')
              return (
                <div key={item.id}>
                  <QueueRow
                    item={item}
                    position={index + 1}
                    reviewing={reviewing}
                    playNext={canPlayNext}
                    onReview={store.reviewRequestById}
                    onRemove={store.removeQueueItemById}
                    onPlayNext={() => void store.dispatchFeaturedRequest()}
                    onBlockTrack={(target) =>
                      target.track &&
                      void store.blockTrack(target.track.id, target.track.title, target.track.artistName)
                    }
                    onBlockArtist={(artist) => void store.blockArtist(artist)}
                  />
                  {reviewing ? <ReviewPanel store={store} /> : null}
                </div>
              )
            })}
          </ul>
        ) : (
          <div className={s.queueEmpty}>
            <p className={s.hint}>
              Fila vazia. Quando alguém digitar <code>{state.settings.twitch.requestCommand} nome da música</code> no chat, o pedido aparece aqui.
            </p>
          </div>
        )}

        <form className={s.addForm} onSubmit={submitManual}>
          <input
            className={cx(s.input, s.addSong)}
            value={store.manualQuery}
            onChange={(event) => store.setManualQuery(event.target.value)}
            placeholder="Adicionar música ou link (Apple Music, Spotify, YouTube)"
            aria-label="Música ou link"
          />
          <input
            className={cx(s.input, s.addFor)}
            value={store.manualUser}
            onChange={(event) => store.setManualUser(event.target.value)}
            placeholder="@viewer"
            aria-label="Quem pediu"
          />
          <button type="submit" className={cx(s.btn, s.btnPrimary)} disabled={busy}>
            Adicionar
          </button>
        </form>
      </section>

      <aside className={s.activity} aria-label="Atividade recente">
        <div className={s.sectionHead} style={{ marginBottom: 10 }}>
          <span className={s.label}>Atividade recente</span>
          <button type="button" className={cx(s.btn, s.btnSmall, s.btnGhost)} onClick={() => store.setView('activity')}>
            Ver tudo
          </button>
        </div>
        <ActivityList entries={recent} />
      </aside>
    </div>
  )
}
