import { useState } from 'react'
import { APP_NAME, DEFAULT_TWITCH_CLIENT_ID, PIXGG_PAGE_URL } from '../branding'
import { cx } from '../format'
import type { AppState, AuthSlot } from '../types'
import s from '../ui.module.css'
import type { AppStore } from '../useAppStore'

export function SaveState({ store }: { store: AppStore }) {
  const text = {
    idle: 'Salvo ✓',
    pending: 'Alterações não salvas…',
    saving: 'Salvando…',
    saved: 'Ajustes salvos ✓',
    error: 'Erro ao salvar — confira o aviso abaixo',
  }[store.saveStatus]
  return (
    <div className={s.saveBar}>
      <span className={s.saveState} aria-live="polite">
        {text}
      </span>
      <button
        type="button"
        className={cx(s.btn, s.btnSmall, s.btnPrimary)}
        disabled={store.saveStatus === 'saving'}
        onClick={() => void store.flushSettings()}
      >
        Salvar ajustes
      </button>
    </div>
  )
}

const SLOTS: Array<{ slot: AuthSlot; title: string; hint: string }> = [
  { slot: 'broadcaster', title: 'Seu canal (Streamer)', hint: 'Chat, Pontos do Canal e Bits' },
  { slot: 'bot', title: 'Conta do Bot', hint: 'Opcional — responder no chat por outra conta' },
]

export function TwitchAccounts({ store, state }: { store: AppStore; state: AppState }) {
  const auth = state.auth
  const pending = auth.pending
  const busy = Boolean(store.busyAction)

  return (
    <>
      {auth.error ? (
        <div className={cx(s.alert, s.alertError)}>
          <span className={s.alertText}>{auth.error}</span>
        </div>
      ) : null}
      {pending ? (
        <div className={s.codeBox}>
          <span className={s.hint}>
            Na Twitch, digite este código para entrar como {pending.slot === 'bot' ? 'conta do bot' : 'seu canal'}:
          </span>
          <span className={s.code}>{pending.userCode}</span>
          <span className={s.hint}>O login conclui automaticamente assim que você autorizar no navegador.</span>
          <div className={s.controls}>
            <button type="button" className={cx(s.btn, s.btnTwitch)} onClick={() => void store.reopenTwitchSignInPage()}>
              Abrir twitch.tv/activate
            </button>
            <button type="button" className={cx(s.btn, s.btnGhost)} onClick={() => void store.abortTwitchSignIn()}>
              Cancelar
            </button>
          </div>
        </div>
      ) : null}
      <div className={s.card}>
        {SLOTS.map(({ slot, title, hint }) => {
          const account = auth[slot]
          return (
            <div key={slot} className={s.cardRow}>
              <span className={cx(s.avatar, !account && s.avatarEmpty)} aria-hidden="true">
                {account ? account.login.slice(0, 2) : '+'}
              </span>
              <span className={s.rowText}>
                <strong>{account ? `@${account.login}` : title}</strong>
                <span>{account ? title : hint}</span>
              </span>
              {account ? (
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, s.btnGhost)}
                  disabled={busy}
                  onClick={() => void store.signOutOfTwitch(slot)}
                >
                  Sair
                </button>
              ) : (
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, s.btnTwitch)}
                  disabled={busy || Boolean(pending)}
                  onClick={() => void store.startTwitchSignIn(slot)}
                >
                  Entrar por código
                </button>
              )}
            </div>
          )
        })}
      </div>
    </>
  )
}

function ChatConnection({ store, state }: { store: AppStore; state: AppState }) {
  const bot = state.botStatus
  const tone =
    bot.state === 'connected'
      ? s.statusGood
      : bot.state === 'error'
        ? s.statusBad
        : bot.state === 'connecting'
          ? s.statusWarn
          : undefined
  const connecting = store.busyAction === 'connect-bot'
  return (
    <div className={cx(s.card, s.cardRow)}>
      <span className={s.rowText}>
        <strong className={tone}>{bot.connected ? 'Conectado ao chat' : bot.status}</strong>
        <span>{bot.detail}</span>
      </span>
      {bot.connected || bot.state === 'connecting' ? (
        <>
          <button type="button" className={cx(s.btn, s.btnSmall)} disabled={connecting} onClick={() => void store.startBot()}>
            Reconectar
          </button>
          <button type="button" className={cx(s.btn, s.btnSmall, s.btnGhost)} onClick={() => void store.stopBot()}>
            Desconectar
          </button>
        </>
      ) : (
        <button type="button" className={cx(s.btn, s.btnSmall, s.btnPrimary)} disabled={connecting} onClick={() => void store.startBot()}>
          {connecting ? 'Conectando…' : 'Conectar ao chat'}
        </button>
      )}
    </div>
  )
}

const POINTS_STATUS = {
  off: { text: 'Desligado', tone: undefined },
  starting: { text: 'Iniciando', tone: s.statusWarn },
  live: { text: 'Ativo', tone: s.statusGood },
  error: { text: 'Precisa de atenção', tone: s.statusBad },
} as const

function ChannelPoints({ store, state }: { store: AppStore; state: AppState }) {
  const draft = store.settingsDraft.channelPoints
  const status = state.channelPoints
  const phase = POINTS_STATUS[status.phase]
  return (
    <section className={s.section} aria-labelledby="points-heading">
      <div className={s.sectionHead}>
        <span id="points-heading" className={s.label}>
          Pontos do Canal (prioridade Normal)
        </span>
        {draft.enabled || status.phase !== 'off' ? <span className={cx(s.statusText, phase.tone)}>{phase.text}</span> : null}
      </div>
      <div className={cx(s.card, s.cardPad)}>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={draft.enabled}
            onChange={(event) => store.updateDraft('channelPoints', { enabled: event.target.checked })}
          />
          Aceitar pedidos via Pontos do Canal (entra como pedido Normal)
        </label>
        {draft.enabled ? (
          <>
            {status.detail || !state.auth.broadcaster ? (
              <p className={cx(s.hint, status.phase === 'error' && s.statusBad)}>
                {status.detail || 'Entre primeiro com a conta do seu canal (Streamer) acima.'}
              </p>
            ) : null}
            <div className={s.grid2}>
              <label className={s.field}>
                Nome da recompensa
                <input
                  className={s.input}
                  value={draft.title}
                  maxLength={45}
                  onChange={(event) => store.updateDraft('channelPoints', { title: event.target.value })}
                />
              </label>
              <label className={s.field}>
                Custo (pontos)
                <input
                  className={s.input}
                  type="number"
                  min={1}
                  value={draft.cost}
                  onChange={(event) => store.updateDraft('channelPoints', { cost: Number(event.target.value) })}
                />
              </label>
            </div>
            <label className={s.check}>
              <input
                type="checkbox"
                checked={draft.pointsOnly}
                onChange={(event) => store.updateDraft('channelPoints', { pointsOnly: event.target.checked })}
              />
              Somente por Pontos — o comando do chat avisa para resgatar a recompensa (mods continuam liberados)
            </label>
          </>
        ) : (
          <p className={s.hint}>
            Disponível para canais Afiliados ou Parceiros da Twitch. O {APP_NAME} cria a recompensa, enfileira cada resgate como Normal e reembolsa automaticamente se não puder entrar.
          </p>
        )}
      </div>
    </section>
  )
}

export function Setup({ store, state }: { store: AppStore; state: AppState }) {
  const [pastedToken, setPastedToken] = useState(false)
  const [pixUrlInput, setPixUrlInput] = useState('')
  const [newBlockedArtist, setNewBlockedArtist] = useState('')
  const [newBlockedTitle, setNewBlockedTitle] = useState('')
  const [newBlockedTrackArtist, setNewBlockedTrackArtist] = useState('')

  const draft = store.settingsDraft
  const signedIn = Boolean(state.auth.bot || state.auth.broadcaster)
  const showToken = !state.auth.available || (!signedIn && (pastedToken || Boolean(state.settings.twitch.oauthToken)))
  const limits = draft.requestLimits
  const channel = draft.twitch.channel.trim().replace(/^#/, '').toLowerCase()
  const botLogin = (state.auth.bot?.login ?? (state.auth.broadcaster ? '' : draft.twitch.botUsername)).trim().toLowerCase()

  const handleSavePixUrl = async () => {
    const ok = await store.savePixggUrl(pixUrlInput)
    if (ok) {
      setPixUrlInput('')
    }
  }

  return (
    <div className={s.page}>
      <section className={s.section} aria-labelledby="twitch-heading">
        <div className={s.sectionHead}>
          <span id="twitch-heading" className={s.label}>
            Twitch & Comandos
          </span>
          <SaveState store={store} />
        </div>
        {state.auth.available ? <TwitchAccounts store={store} state={state} /> : null}
        <div className={s.grid2}>
          <label className={s.field}>
            Canal da Twitch
            <input
              className={s.input}
              value={draft.twitch.channel}
              onChange={(event) => store.updateDraft('twitch', { channel: event.target.value })}
              placeholder="delte__"
            />
          </label>
          <label className={s.field}>
            Comando de pedido
            <input
              className={s.input}
              value={draft.twitch.requestCommand}
              onChange={(event) => store.updateDraft('twitch', { requestCommand: event.target.value })}
              placeholder="!sr"
            />
          </label>
          <label className={s.field} style={{ gridColumn: '1 / -1' }}>
            Client ID da Twitch (opcional — padrão embutido: {DEFAULT_TWITCH_CLIENT_ID})
            <input
              className={s.input}
              value={draft.twitch.clientIdOverride}
              onChange={(event) => store.updateDraft('twitch', { clientIdOverride: event.target.value })}
              placeholder={`Deixe vazio para usar o padrão (${DEFAULT_TWITCH_CLIENT_ID})`}
            />
          </label>
          {showToken ? (
            <>
              <label className={s.field}>
                Usuário do bot
                <input
                  className={s.input}
                  value={draft.twitch.botUsername}
                  onChange={(event) => store.updateDraft('twitch', { botUsername: event.target.value })}
                />
              </label>
              <label className={s.field}>
                Token OAuth manual
                <input
                  className={s.input}
                  type="password"
                  value={draft.twitch.oauthToken}
                  onChange={(event) => store.updateDraft('twitch', { oauthToken: event.target.value })}
                  placeholder="oauth:..."
                />
              </label>
            </>
          ) : null}
        </div>
        <p className={s.hint}>
          Comandos ativos no chat: <code>{draft.twitch.requestCommand || '!sr'}</code>, <code>!remove</code>, <code>!song</code>, <code>!queue</code>, <code>!listen</code> e <code>!skip</code> (somente mods e streamer).
        </p>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={draft.twitch.autoConnect}
            onChange={(event) => store.updateDraft('twitch', { autoConnect: event.target.checked })}
          />
          Conectar ao chat automaticamente ao abrir o {APP_NAME}
        </label>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={draft.twitch.announceSongs}
            onChange={(event) => store.updateDraft('twitch', { announceSongs: event.target.checked })}
          />
          Anunciar cada nova música no chat (também ativa o modo Ouvir Juntos)
        </label>
        {draft.twitch.announceSongs && botLogin && botLogin !== channel ? (
          <label className={s.check}>
            <input
              type="checkbox"
              checked={draft.twitch.announceInBotChannel}
              onChange={(event) => store.updateDraft('twitch', { announceInBotChannel: event.target.checked })}
            />
            Anunciar no chat de @{botLogin} para não poluir seu chat principal
          </label>
        ) : null}
        {state.auth.available && !signedIn && !state.settings.twitch.oauthToken ? (
          <label className={s.check}>
            <input type="checkbox" checked={pastedToken} onChange={(event) => setPastedToken(event.target.checked)} />
            Usar token OAuth colado manualmente (avançado)
          </label>
        ) : null}
        <ChatConnection store={store} state={state} />
      </section>

      <section className={s.section} aria-labelledby="paid-heading">
        <div className={s.sectionHead}>
          <span id="paid-heading" className={s.label}>
            Pedidos Pagos (PixGG & Bits — Fura-fila com aprovação)
          </span>
          <span className={cx(s.statusText, state.pixgg.phase === 'live' ? s.statusGood : state.pixgg.phase === 'error' ? s.statusBad : undefined)}>
            {state.pixgg.phase === 'live' ? 'PixGG conectado' : state.pixgg.configured ? state.pixgg.phase : 'PixGG sem URL'}
          </span>
        </div>
        <div className={cx(s.card, s.cardPad)}>
          <p className={s.hint}>
            Página pública de doação: <code>{PIXGG_PAGE_URL}</code>. Exige <code>{draft.twitch.requestCommand || '!sr'}</code> na mensagem da doação/Cheer. Acima do mínimo, o pedido entra em <strong>Pedidos pagos</strong> e só fura a fila quando você clicar em <strong>Adicionar</strong>. Abaixo do mínimo, nada é avisado no chat.
          </p>
          <div className={s.grid2}>
            <label className={s.check}>
              <input
                type="checkbox"
                checked={draft.paid.pixggEnabled}
                onChange={(event) => store.updateDraft('paid', { pixggEnabled: event.target.checked })}
              />
              Ativar pedidos por PixGG
            </label>
            <label className={s.check}>
              <input
                type="checkbox"
                checked={draft.paid.bitsEnabled}
                onChange={(event) => store.updateDraft('paid', { bitsEnabled: event.target.checked })}
              />
              Ativar pedidos por Bits (Cheer)
            </label>
            <label className={s.field}>
              Mínimo PixGG (R$)
              <input
                className={s.input}
                type="number"
                step="0.50"
                min={0.5}
                value={draft.paid.minPixBrl}
                onChange={(event) => store.updateDraft('paid', { minPixBrl: Number(event.target.value) })}
              />
            </label>
            <label className={s.field}>
              Mínimo Bits (Cheer)
              <input
                className={s.input}
                type="number"
                min={1}
                value={draft.paid.minBits}
                onChange={(event) => store.updateDraft('paid', { minBits: Number(event.target.value) })}
              />
            </label>
          </div>

          <div className={s.secretBox}>
            <label className={s.field}>
              URL privada do widget de alertas PixGG (salva criptografada no cofre do Windows)
              <input
                className={s.input}
                type="password"
                value={pixUrlInput}
                onChange={(event) => setPixUrlInput(event.target.value)}
                placeholder={state.pixgg.configured ? `Salva: ${state.pixgg.maskedUrl} — cole outra para substituir` : 'https://pixgg.com/alerts/...'}
              />
            </label>
            <div className={s.controls}>
              <button
                type="button"
                className={cx(s.btn, s.btnSmall, s.btnPrimary)}
                disabled={!pixUrlInput.trim() || store.busyAction === 'save-pixgg-url'}
                onClick={() => void handleSavePixUrl()}
              >
                Salvar URL do PixGG
              </button>
              {state.pixgg.configured ? (
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, s.btnGhost)}
                  onClick={() => void store.savePixggUrl('')}
                >
                  Remover URL
                </button>
              ) : null}
            </div>
            {state.pixgg.detail ? <p className={s.hint}>{state.pixgg.detail}</p> : null}
          </div>
        </div>
      </section>

      <section className={s.section} aria-labelledby="limits-heading">
        <span id="limits-heading" className={s.label}>
          Prioridade e Limites da Fila
        </span>
        <div className={cx(s.card, s.cardPad)}>
          <p className={s.hint}>
            Ordem de prioridade: <strong>PixGG &gt; Bits &gt; Sub/VIP &gt; Normal</strong> (Pontos do canal entra como Normal). Mods e streamer não têm limite.
          </p>
          <div className={s.grid3}>
            <label className={s.field}>
              Limite Normal / pessoa
              <input
                className={s.input}
                type="number"
                min={1}
                max={50}
                value={limits.maxPerUser}
                onChange={(event) => store.updateDraft('requestLimits', { maxPerUser: Number(event.target.value) })}
              />
            </label>
            <label className={s.field}>
              Limite Sub / VIP / pessoa
              <input
                className={s.input}
                type="number"
                min={1}
                max={50}
                value={limits.maxPerUserSubVip}
                onChange={(event) => store.updateDraft('requestLimits', { maxPerUserSubVip: Number(event.target.value) })}
              />
            </label>
            <label className={s.field}>
              Extra Pago (+ slots)
              <input
                className={s.input}
                type="number"
                min={0}
                max={20}
                value={limits.paidExtraSlots}
                onChange={(event) => store.updateDraft('requestLimits', { paidExtraSlots: Number(event.target.value) })}
              />
            </label>
            <label className={s.field}>
              Máximo total na fila
              <input
                className={s.input}
                type="number"
                min={1}
                max={500}
                value={limits.maxQueueSize}
                onChange={(event) => store.updateDraft('requestLimits', { maxQueueSize: Number(event.target.value) })}
              />
            </label>
            <label className={s.field}>
              Duração máxima (min)
              <input
                className={s.input}
                type="number"
                min={1}
                max={30}
                value={limits.maxTrackMinutes}
                onChange={(event) => store.updateDraft('requestLimits', { maxTrackMinutes: Number(event.target.value) })}
              />
            </label>
          </div>
          <label className={s.check}>
            <input
              type="checkbox"
              checked={limits.allowLinks}
              onChange={(event) => store.updateDraft('requestLimits', { allowLinks: event.target.checked })}
            />
            Aceitar links (Apple Music, Spotify, YouTube e YouTube Music)
          </label>
        </div>
      </section>

      <section className={s.section} aria-labelledby="moderation-heading">
        <span id="moderation-heading" className={s.label}>
          Bloqueios e Faixas Explícitas
        </span>
        <div className={cx(s.card, s.cardPad)}>
          <label className={s.check}>
            <input
              type="checkbox"
              checked={draft.moderation.blockExplicit}
              onChange={(event) => store.updateDraft('moderation', { blockExplicit: event.target.checked })}
            />
            Bloquear faixas explícitas (desligado por padrão — quando desligado, sempre prefere a versão explícita)
          </label>

          <div className={s.modBlock}>
            <span className={s.label}>Artistas bloqueados ({draft.moderation.blockedArtists.length})</span>
            <div className={s.inlineForm}>
              <input
                className={s.input}
                value={newBlockedArtist}
                onChange={(event) => setNewBlockedArtist(event.target.value)}
                placeholder="Nome do artista para bloquear"
              />
              <button
                type="button"
                className={cx(s.btn, s.btnSmall)}
                disabled={!newBlockedArtist.trim()}
                onClick={() => {
                  const v = newBlockedArtist.trim()
                  setNewBlockedArtist('')
                  void store.blockArtist(v)
                }}
              >
                Bloquear artista
              </button>
            </div>
            {draft.moderation.blockedArtists.length > 0 ? (
              <div className={s.tagList}>
                {draft.moderation.blockedArtists.map((artist) => (
                  <span key={artist} className={s.tag}>
                    {artist}
                    <button type="button" onClick={() => void store.unblockArtist(artist)} aria-label={`Desbloquear ${artist}`}>
                      ×
                    </button>
                  </span>
                ))}
              </div>
            ) : (
              <p className={s.hint}>Nenhum artista bloqueado.</p>
            )}
          </div>

          <div className={s.modBlock}>
            <span className={s.label}>Músicas bloqueadas ({draft.moderation.blockedTracks.length})</span>
            <div className={s.inlineForm}>
              <input
                className={s.input}
                value={newBlockedTitle}
                onChange={(event) => setNewBlockedTitle(event.target.value)}
                placeholder="Nome da música"
              />
              <input
                className={s.input}
                value={newBlockedTrackArtist}
                onChange={(event) => setNewBlockedTrackArtist(event.target.value)}
                placeholder="Artista (opcional)"
              />
              <button
                type="button"
                className={cx(s.btn, s.btnSmall)}
                disabled={!newBlockedTitle.trim()}
                onClick={() => {
                  const title = newBlockedTitle.trim()
                  const artist = newBlockedTrackArtist.trim()
                  setNewBlockedTitle('')
                  setNewBlockedTrackArtist('')
                  void store.blockTrack(null, title, artist)
                }}
              >
                Bloquear música
              </button>
            </div>
            {draft.moderation.blockedTracks.length > 0 ? (
              <div className={s.tagList}>
                {draft.moderation.blockedTracks.map((track, idx) => (
                  <span key={`${track.id ?? track.title}-${idx}`} className={s.tag}>
                    {track.title}
                    {track.artist ? ` — ${track.artist}` : ''}
                    <button type="button" onClick={() => void store.unblockTrack(idx)} aria-label={`Desbloquear ${track.title}`}>
                      ×
                    </button>
                  </span>
                ))}
              </div>
            ) : (
              <p className={s.hint}>Nenhuma música bloqueada.</p>
            )}
          </div>
        </div>
      </section>

      {state.auth.available ? <ChannelPoints store={store} state={state} /> : null}

      <section className={s.section} aria-labelledby="player-heading">
        <span id="player-heading" className={s.label}>
          Apple Music, Playlist & Player
        </span>
        <div className={cx(s.card, s.cardPad)}>
          <div className={s.grid2}>
            <label className={s.field}>
              País do catálogo Apple Music
              <input
                className={s.input}
                value={draft.appleMusic.storefront}
                maxLength={5}
                onChange={(event) => store.updateDraft('appleMusic', { storefront: event.target.value })}
                placeholder="br"
              />
            </label>
            <label className={s.field}>
              Saída de áudio do player
              <select
                className={s.input}
                value={state.settings.player.audioOutputDevice}
                onChange={(event) => void store.setAudioOutputDevice(event.target.value)}
              >
                <option value="">Padrão do Windows</option>
                {state.probe.outputDevices.map((device) => (
                  <option key={device.id} value={device.id}>
                    {device.label || device.id}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <label className={s.check}>
            <input
              type="checkbox"
              checked={draft.appleMusic.saveToPlaylist}
              onChange={(event) => store.updateDraft('appleMusic', { saveToPlaylist: event.target.checked })}
            />
            Salvar automaticamente pedidos aceitos numa playlist fixa do Apple Music
          </label>
          {draft.appleMusic.saveToPlaylist ? (
            <label className={s.field}>
              Nome da playlist no Apple Music (criada ou reutilizada automaticamente)
              <input
                className={s.input}
                value={draft.appleMusic.playlistName}
                onChange={(event) => store.updateDraft('appleMusic', { playlistName: event.target.value })}
                placeholder="Pedidos da Live"
              />
            </label>
          ) : null}
          <label className={s.check}>
            <input
              type="checkbox"
              checked={state.settings.player.mediaKeys}
              onChange={(event) => void store.setMediaKeysEnabled(event.target.checked)}
            />
            Usar teclas de mídia do teclado para controlar o player
          </label>
        </div>
      </section>
    </div>
  )
}
