import { getVersion } from '@tauri-apps/api/app'
import { useDeferredValue, useEffect, useMemo, useState } from 'react'
import { APP_NAME, UPSTREAM_REPO_URL, FORK_REPO_URL } from '../branding'
import type { AppStore } from '../useAppStore'
import type { AppState } from '../types'
import s from '../ui.module.css'
import { playerConnectionState } from '../utils'
import { activityEntries, cx, type ActivityMode } from '../format'
import { CheckIcon } from './common'
import { ActivityList } from './Desk'
import { SaveState, TwitchAccounts } from './Setup'

// ---- Overlay, OBS Dock & Stream Deck ----------------------------------------------

const OVERLAY_STYLES: Array<{ key: string; name: string; hint: string; size: string; frameHeight: number }> = [
  {
    key: 'default',
    name: 'Cristal transparente (Padrão)',
    hint: 'Vidro azul-noite translúcido 560 × 240 com borda furta-cor, capa, progresso e "A seguir".',
    size: '560 × 240',
    frameHeight: 268,
  },
  {
    key: 'cena',
    name: 'Cena / Fundo escuro',
    hint: 'Mesmo visual cristal sobre fundo escuro suave para cenas de Iniciando ou Já Volto.',
    size: '560 × 240',
    frameHeight: 268,
  },
]

const STREAM_DECK_ENDPOINTS = [
  { key: 'skip', label: 'Pular música', path: '/control/skip' },
  { key: 'pause', label: 'Pausar / Continuar', path: '/control/pause' },
  { key: 'open', label: 'Abrir pedidos', path: '/control/requests/open' },
  { key: 'close', label: 'Fechar pedidos', path: '/control/requests/close' },
  { key: 'toggle', label: 'Alternar pedidos (abrir/fechar)', path: '/control/requests/toggle' },
] as const

export function Overlay({ store, state }: { store: AppStore; state: AppState }) {
  const draft = store.settingsDraft.overlay
  const port = state.settings.overlay.port
  const base = `http://127.0.0.1:${port}`
  const [previewing, setPreviewing] = useState('default')
  const [copied, setCopied] = useState<string | null>(null)
  const [token, setToken] = useState('')
  const [showToken, setShowToken] = useState(false)

  useEffect(() => {
    let alive = true
    void store.getControlToken().then((value) => {
      if (alive && value) {
        setToken(value)
      }
    })
    return () => {
      alive = false
    }
  }, [store])

  const addressFor = (key: string) => (key === 'default' ? `${base}/` : `${base}/?style=${key}`)
  const dockUrl = token ? `${base}/dock?token=${encodeURIComponent(token)}` : `${base}/dock?token=...`

  const copyText = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text)
      setCopied(key)
      window.setTimeout(() => setCopied(null), 1500)
    } catch {
      store.setNotice('Não foi possível acessar a área de transferência. Copie o endereço manualmente.')
    }
  }

  const regenerateToken = async () => {
    const fresh = await store.regenerateControlToken()
    if (fresh) {
      setToken(fresh)
    }
  }

  const shown = OVERLAY_STYLES.find((option) => option.key === previewing) ?? OVERLAY_STYLES[0]

  return (
    <div className={s.page}>
      <section className={s.section}>
        <div className={s.sectionHead}>
          <span className={s.label}>Overlay do OBS (560 × 240)</span>
          <SaveState store={store} />
        </div>
        {state.settings.overlay.enabled ? (
          <iframe
            key={`${port}-${shown.key}`}
            className={s.previewFrame}
            style={{ height: shown.frameHeight }}
            title={`Prévia do overlay ${shown.name}`}
            src={`${addressFor(shown.key)}${shown.key === 'default' ? '?' : '&'}preview&demo&embedded`}
          />
        ) : (
          <p className={s.hint}>O servidor local do overlay está desligado em Avançado.</p>
        )}
        <p className={s.hint}>
          No OBS, adicione uma fonte de <strong>Navegador</strong> com largura <code>560</code> e altura <code>240</code>. O fundo é
          transparente, a fonte Montserrat já vai embutida e a URL do overlay é somente leitura em <code>127.0.0.1</code>.
        </p>
        <div className={s.styleList}>
          {OVERLAY_STYLES.map((option) => (
            <div key={option.key} className={cx(s.styleRow, previewing === option.key && s.styleRowActive)}>
              <button
                type="button"
                className={s.styleRowMain}
                aria-pressed={previewing === option.key}
                onClick={() => setPreviewing(option.key)}
              >
                <strong>{option.name}</strong>
                <span>{option.hint}</span>
                <span className={s.styleRowMeta}>
                  <code>{addressFor(option.key)}</code> · {option.size}
                </span>
              </button>
              <button
                type="button"
                className={cx(s.btn, s.btnSmall)}
                onClick={() => void copyText(option.key, addressFor(option.key))}
              >
                {copied === option.key ? 'Copiado' : 'Copiar'}
              </button>
            </div>
          ))}
        </div>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={draft.artColors}
            onChange={(event) => store.updateDraft('overlay', { artColors: event.target.checked })}
          />
          Destacar borda suave com cores da capa (desligado = paleta cristal padrão)
        </label>
      </section>

      <section className={s.section}>
        <span className={s.label}>Painel de controle como Dock no OBS</span>
        <div className={cx(s.card, s.cardPad)}>
          <p className={s.hint}>
            No OBS, abra <strong>Painéis → Painéis personalizados de navegador</strong> (Custom Browser Docks), dê o nome{' '}
            <strong>{APP_NAME}</strong> e cole a URL protegida abaixo. Você controla player, fila, pedidos pagos e abertura de pedidos
            sem sair do OBS.
          </p>
          <div className={s.tokenBox}>
            <code>{showToken ? dockUrl : `${base}/dock?token=••••••••••••••••••••`}</code>
            <div className={s.controls}>
              <button
                type="button"
                className={cx(s.btn, s.btnSmall, s.btnPrimary)}
                disabled={!token}
                onClick={() => void copyText('dock', dockUrl)}
              >
                {copied === 'dock' ? 'URL copiada' : 'Copiar URL do Dock'}
              </button>
              <button
                type="button"
                className={cx(s.btn, s.btnSmall, s.btnGhost)}
                onClick={() => setShowToken((value) => !value)}
              >
                {showToken ? 'Ocultar token' : 'Mostrar token'}
              </button>
            </div>
          </div>
          <p className={s.hint}>
            Segurança: o Dock exige o token local (criptografado com DPAPI do Windows) e remove <code>?token=</code> da barra após abrir.
            Nunca compartilhe esta URL na live.
          </p>
        </div>
      </section>

      <section className={s.section}>
        <div className={s.sectionHead}>
          <span className={s.label}>Stream Deck (endpoints HTTP locais com token)</span>
          <button
            type="button"
            className={cx(s.btn, s.btnSmall, s.btnGhost)}
            disabled={store.busyAction === 'regen-token'}
            onClick={() => void regenerateToken()}
          >
            Gerar novo token
          </button>
        </div>
        <div className={cx(s.card, s.cardPad)}>
          <p className={s.hint}>
            Configure no Stream Deck uma ação <strong>Sistema → Site (em segundo plano)</strong> ou requisição <code>POST</code>/<code>GET</code>{' '}
            com o cabeçalho <code>X-Stage-Token</code> ou <code>?token=...</code>. Só aceita conexões de <code>127.0.0.1</code>.
          </p>
          <div className={s.endpointList}>
            {STREAM_DECK_ENDPOINTS.map((ep) => {
              const fullUrl = token ? `${base}${ep.path}?token=${encodeURIComponent(token)}` : `${base}${ep.path}?token=...`
              return (
                <div key={ep.key} className={s.endpointRow}>
                  <span className={s.rowText}>
                    <strong>{ep.label}</strong>
                    <code>{ep.path}</code>
                  </span>
                  <button
                    type="button"
                    className={cx(s.btn, s.btnSmall)}
                    disabled={!token}
                    onClick={() => void copyText(`sd-${ep.key}`, fullUrl)}
                  >
                    {copied === `sd-${ep.key}` ? 'Copiado' : 'Copiar URL'}
                  </button>
                </div>
              )
            })}
          </div>
          <p className={s.hint}>
            Ao gerar um novo token, atualize a URL do Dock no OBS e os botões do Stream Deck.
          </p>
        </div>
      </section>

      <section className={s.section}>
        <span className={s.label}>O que mostrar no overlay</span>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={draft.showQueue}
            onChange={(event) => store.updateDraft('overlay', { showQueue: event.target.checked })}
          />
          Mostrar bloco "A seguir"
        </label>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={draft.showHint}
            onChange={(event) => store.updateDraft('overlay', { showHint: event.target.checked })}
          />
          Mostrar dica de como pedir ({state.settings.twitch.requestCommand || '!sr'})
        </label>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={draft.showWhilePaused}
            onChange={(event) => store.updateDraft('overlay', { showWhilePaused: event.target.checked })}
          />
          Manter visível enquanto pausado
        </label>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={draft.popUpSeconds > 0}
            onChange={(event) => store.updateDraft('overlay', { popUpSeconds: event.target.checked ? 10 : 0 })}
          />
          Aparecer quando começa uma música e depois ocultar
        </label>
        <div className={s.grid2}>
          {draft.popUpSeconds > 0 ? (
            <label className={s.field}>
              Segundos na tela
              <input
                className={s.input}
                type="number"
                min={3}
                max={60}
                value={draft.popUpSeconds}
                onChange={(event) => store.updateDraft('overlay', { popUpSeconds: Number(event.target.value) })}
              />
            </label>
          ) : null}
          <label className={s.field}>
            Músicas em "A seguir"
            <input
              className={s.input}
              type="number"
              min={1}
              max={10}
              value={draft.queueCount}
              onChange={(event) => store.updateDraft('overlay', { queueCount: Number(event.target.value) })}
            />
          </label>
        </div>
      </section>

      <section className={s.section}>
        <div className={s.sectionHead}>
          <span className={s.label}>Avançado</span>
          <button type="button" className={cx(s.btn, s.btnSmall, s.btnGhost)} onClick={() => void store.openOverlayPreview()}>
            Abrir no navegador
          </button>
        </div>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={draft.enabled}
            onChange={(event) => store.updateDraft('overlay', { enabled: event.target.checked })}
          />
          Ativar servidor local (overlay, dock e Stream Deck)
        </label>
        <div className={s.grid2}>
          <label className={s.field}>
            Porta local (127.0.0.1)
            <input
              className={s.input}
              type="number"
              min={1024}
              max={65535}
              value={draft.port}
              onChange={(event) => store.updateDraft('overlay', { port: Number(event.target.value) })}
            />
          </label>
        </div>
      </section>
    </div>
  )
}

// ---- Atividade --------------------------------------------------------------------

const MODES: Array<{ key: ActivityMode; label: string }> = [
  { key: 'requests', label: 'Pedidos' },
  { key: 'problems', label: 'Problemas' },
  { key: 'all', label: 'Tudo' },
]

export function Activity({ store, state }: { store: AppStore; state: AppState }) {
  const [mode, setMode] = useState<ActivityMode>('requests')
  const deferredMode = useDeferredValue(mode)
  const entries = useMemo(() => activityEntries(state.logs, deferredMode), [state.logs, deferredMode])
  return (
    <div className={s.page}>
      <div className={s.sectionHead}>
        <div className={s.filters} role="group" aria-label="Filtrar atividade">
          {MODES.map((item) => (
            <button
              key={item.key}
              type="button"
              className={cx(s.navItem, mode === item.key && s.navItemActive)}
              aria-pressed={mode === item.key}
              onClick={() => setMode(item.key)}
            >
              {item.label}
            </button>
          ))}
        </div>
        <button type="button" className={cx(s.btn, s.btnSmall, s.btnGhost)} onClick={() => void store.copyDebugSummary()}>
          Copiar resumo
        </button>
      </div>
      <ActivityList entries={entries} />
    </div>
  )
}

// ---- Ajuda & Créditos -------------------------------------------------------------

export function Help({ store, state }: { store: AppStore; state: AppState }) {
  const [version, setVersion] = useState('')
  useEffect(() => {
    getVersion()
      .then(setVersion)
      .catch(() => undefined)
  }, [])
  const probe = state.probe

  return (
    <div className={s.page}>
      <section className={s.section}>
        <span className={s.label}>Algum problema?</span>
        <div className={cx(s.card, s.cardPad)}>
          <p className={s.hint}>
            Gerar relatório salva um pacote de diagnóstico (ajustes, fila e logs recentes — sem senhas, tokens ou URLs secretas do PixGG)
            e abre a pasta no Explorador do Windows.
          </p>
          <div className={s.controls}>
            <button
              type="button"
              className={cx(s.btn, s.btnPrimary)}
              disabled={store.busyAction === 'report-problem'}
              onClick={() => void store.reportProblem()}
            >
              Reportar problema
            </button>
            <button type="button" className={cx(s.btn, s.btnGhost)} onClick={() => void store.copyDebugSummary()}>
              Copiar resumo
            </button>
          </div>
        </div>
      </section>

      <section className={s.section}>
        <span className={s.label}>Versão e atualizações</span>
        <div className={cx(s.card, s.cardRow)}>
          <span className={s.rowText}>
            <strong>
              {APP_NAME} {version ? `v${version}` : ''}
            </strong>
            <span>
              {state.update
                ? `Versão ${state.update.version} disponível.`
                : 'As atualizações deste fork são verificadas no repositório oficial do projeto.'}
            </span>
          </span>
          <button
            type="button"
            className={cx(s.btn, s.btnSmall)}
            disabled={store.busyAction === 'check-updates'}
            onClick={() => void store.checkForUpdates()}
          >
            {store.busyAction === 'check-updates' ? 'Verificando…' : 'Verificar agora'}
          </button>
        </div>
      </section>

      <section className={s.section}>
        <span className={s.label}>Seus dados</span>
        <p className={s.hint}>
          Os ajustes, a fila e o histórico ficam na pasta <code>data</code>
          {state.storage.mode === 'portable' ? ' ao lado do executável' : ''}. Tokens da Twitch, URL do PixGG e token do Stream Deck são
          criptografados com DPAPI na sua conta do Windows.
        </p>
        <div className={s.controls}>
          <button type="button" className={s.btn} onClick={() => void store.openDataFolder()}>
            Abrir pasta de dados
          </button>
          <button type="button" className={cx(s.btn, s.btnGhost)} onClick={() => void store.exportLogsAndState()}>
            Salvar diagnóstico
          </button>
        </div>
      </section>

      <section className={s.section}>
        <span className={s.label}>Licença GPL-3.0 e créditos</span>
        <div className={cx(s.card, s.cardPad)}>
          <p className={s.hint}>
            <strong>{APP_NAME}</strong> é software livre sob licença <strong>GNU GPL-3.0</strong>, desenvolvido como fork oficial do{' '}
            <code>kerdylives-beep/applecrap</code> ({UPSTREAM_REPO_URL}). Código-fonte deste fork: <code>{FORK_REPO_URL}</code>.
          </p>
          <p className={s.hint}>
            Áudio do player web do Apple Music toca em 256 kbps AAC (padrão web — acima do limite de áudio da Twitch).
          </p>
        </div>
      </section>

      <details className={s.details}>
        <summary>Detalhes técnicos do player</summary>
        <div className={s.detailsBody}>
          <span>
            Status: {probe.status || 'Desconhecido'} ({playerConnectionState(probe)})
          </span>
          <span>Qualidade: {probe.bitrate ? `${probe.bitrate} kbps AAC` : 'Desconhecida'}</span>
          <span>
            Confiança: {Math.round(probe.confidence * 100)}% — {probe.explanation}
          </span>
          {probe.lastError ? <span>Último erro: {probe.lastError}</span> : null}
        </div>
      </details>
    </div>
  )
}

// ---- Primeiro uso ------------------------------------------------------------------

function Step({ number, done, title, children }: { number: number; done: boolean; title: string; children: React.ReactNode }) {
  return (
    <li className={cx(s.step, done && s.stepDone)}>
      <span className={s.stepNum} aria-label={done ? 'Concluído' : undefined}>
        {done ? <CheckIcon /> : number}
      </span>
      <div className={s.stepBody}>
        <h2>{title}</h2>
        {children}
      </div>
    </li>
  )
}

export function FirstRun({ store, state, onFinish }: { store: AppStore; state: AppState; onFinish: () => void }) {
  const player = playerConnectionState(state.probe)
  const appleDone = player === 'connected'
  const twitchDone = Boolean(state.auth.broadcaster || state.auth.bot || state.settings.twitch.oauthToken)
  const chatDone = state.botStatus.connected
  const allDone = appleDone && twitchDone && chatDone

  return (
    <div className={s.firstRun}>
      <div>
        <h1 className={s.firstRunTitle}>Vamos configurar o {APP_NAME}</h1>
        <p className={s.hint}>Três passos rápidos. Você só precisa fazer isso uma vez.</p>
      </div>
      <ol className={s.steps}>
        <Step number={1} done={appleDone} title="Entrar no Apple Music">
          <p className={s.hint}>
            {appleDone
              ? 'O player está conectado e pronto.'
              : player === 'sign-in-required'
                ? 'Abra o player e entre na sua conta do Apple Music. Depois disso ele permanece logado.'
                : 'O player está iniciando em segundo plano…'}
          </p>
          {appleDone ? null : (
            <div className={s.controls}>
              <button
                type="button"
                className={cx(s.btn, player === 'sign-in-required' && s.btnPrimary)}
                onClick={store.showPlayer}
              >
                Abrir player
              </button>
            </div>
          )}
        </Step>
        <Step number={2} done={twitchDone} title="Entrar na Twitch (código de dispositivo)">
          {state.auth.available ? (
            <>
              <p className={s.hint}>
                Entre como seu canal usando o código da Twitch (Client ID público já embutido). Uma conta de bot separada é opcional.
              </p>
              <TwitchAccounts store={store} state={state} />
            </>
          ) : (
            <p className={s.hint}>Adicione o nome e token do bot em Ajustes.</p>
          )}
        </Step>
        <Step number={3} done={chatDone} title="Conectar ao chat">
          <div className={s.grid2}>
            <label className={s.field}>
              Canal
              <input
                className={s.input}
                value={store.settingsDraft.twitch.channel}
                onChange={(event) => store.updateDraft('twitch', { channel: event.target.value })}
                placeholder="delte__"
              />
            </label>
            <label className={s.field}>
              Comando de pedido
              <input
                className={s.input}
                value={store.settingsDraft.twitch.requestCommand}
                onChange={(event) => store.updateDraft('twitch', { requestCommand: event.target.value })}
              />
            </label>
          </div>
          <div className={s.controls}>
            <button
              type="button"
              className={cx(s.btn, !chatDone && twitchDone && s.btnPrimary)}
              disabled={!twitchDone || store.busyAction === 'connect-bot'}
              onClick={() => {
                if (!store.settingsDraft.twitch.autoConnect) {
                  store.updateDraft('twitch', { autoConnect: true })
                }
                void store.startBot()
              }}
            >
              {chatDone ? 'Conectado' : 'Conectar'}
            </button>
            <span className={s.hint}>{state.botStatus.detail}</span>
          </div>
        </Step>
      </ol>
      <div className={s.controls}>
        <button type="button" className={cx(s.btn, allDone && s.btnPrimary)} onClick={onFinish}>
          {allDone ? 'Tudo pronto — ir para a fila' : 'Configurar depois'}
        </button>
      </div>
    </div>
  )
}
