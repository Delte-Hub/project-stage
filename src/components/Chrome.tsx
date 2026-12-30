import { invoke } from '@tauri-apps/api/core'
import { useState, type MouseEvent } from 'react'
import faviconUrl from '../../img/icon-small.svg'
import { APP_NAME } from '../branding'
import { cx } from '../format'
import type { AppState, ViewKey } from '../types'
import s from '../ui.module.css'
import type { AppStore } from '../useAppStore'
import { playerConnectionState } from '../utils'
import { CloseIcon } from './common'

type Tone = 'good' | 'warn' | 'bad' | 'off'

function Dot({ label, tone, title }: { label: string; tone: Tone; title: string }) {
  return (
    <span
      className={cx(
        s.dot,
        tone === 'good' && s.dotGood,
        tone === 'warn' && s.dotWarn,
        tone === 'bad' && s.dotBad,
      )}
      title={title}
    >
      {label}
    </span>
  )
}

function statusDots(state: AppState) {
  const player = playerConnectionState(state.probe)
  const dots: Array<{ label: string; tone: Tone; title: string }> = [
    {
      label: 'Player',
      tone: player === 'connected' ? 'good' : player === 'sign-in-required' ? 'warn' : 'off',
      title:
        player === 'connected'
          ? 'Player Apple Music conectado'
          : player === 'sign-in-required'
            ? 'Entre no Apple Music dentro da janela do Player'
            : 'Iniciando player do Apple Music',
    },
    {
      label: 'Chat',
      tone:
        state.botStatus.state === 'connected'
          ? 'good'
          : state.botStatus.state === 'connecting'
            ? 'warn'
            : state.botStatus.state === 'error'
              ? 'bad'
              : 'off',
      title: state.botStatus.detail || state.botStatus.status,
    },
    {
      label: state.settings.requestLimits.requestsOpen ? 'Aberto' : 'Fechado',
      tone: state.settings.requestLimits.requestsOpen ? 'good' : 'bad',
      title: state.settings.requestLimits.requestsOpen
        ? 'Pedidos no chat abertos'
        : 'Pedidos no chat fechados',
    },
  ]
  if (state.pixgg.configured) {
    dots.push({
      label: 'PixGG',
      tone:
        state.pixgg.phase === 'live'
          ? 'good'
          : state.pixgg.phase === 'connecting'
            ? 'warn'
            : state.pixgg.phase === 'error'
              ? 'bad'
              : 'off',
      title: state.pixgg.detail || 'Alertas PixGG',
    })
  }
  if (state.settings.channelPoints.enabled) {
    const phase = state.channelPoints.phase
    dots.push({
      label: 'Pontos',
      tone: phase === 'live' ? 'good' : phase === 'starting' ? 'warn' : phase === 'error' ? 'bad' : 'off',
      title: state.channelPoints.detail || 'Pontos do Canal',
    })
  }
  return dots
}

export function TitleBar({ state, onSecret }: { state: AppState; onSecret: () => void }) {
  const [wiggling, setWiggling] = useState(false)
  const startDrag = (event: MouseEvent<HTMLElement>) => {
    if (event.button === 0 && !(event.target as HTMLElement).closest('button')) {
      void invoke('window_start_drag')
    }
  }
  const toggleMaximize = (event: MouseEvent<HTMLElement>) => {
    if (!(event.target as HTMLElement).closest('button')) {
      void invoke('window_toggle_maximize')
    }
  }

  return (
    <header className={s.titleBar} onMouseDown={startDrag} onDoubleClick={toggleMaximize}>
      <div className={s.brand}>
        <button
          type="button"
          className={s.brandButton}
          tabIndex={-1}
          aria-hidden="true"
          onClick={(event) => {
            if (event.detail === 3) {
              setWiggling(true)
              onSecret()
            }
          }}
        >
          <img
            className={cx(s.brandIcon, wiggling && s.wiggle)}
            src={faviconUrl}
            alt=""
            onAnimationEnd={() => setWiggling(false)}
          />
        </button>
        <span className={s.brandName}>{APP_NAME}</span>
      </div>
      <div className={s.statusDots}>
        {statusDots(state).map((dot) => (
          <Dot key={dot.label} {...dot} />
        ))}
      </div>
      <div className={s.windowControls}>
        <button
          type="button"
          className={s.windowControl}
          aria-label="Minimizar"
          onClick={() => void invoke('window_minimize')}
        >
          &#8211;
        </button>
        <button
          type="button"
          className={s.windowControl}
          aria-label="Maximizar"
          onClick={() => void invoke('window_toggle_maximize')}
        >
          &#9633;
        </button>
        <button
          type="button"
          className={cx(s.windowControl, s.windowClose)}
          aria-label="Fechar"
          onClick={() => void invoke('window_close')}
        >
          &#215;
        </button>
      </div>
    </header>
  )
}

const VIEWS: Array<{ key: ViewKey; label: string }> = [
  { key: 'desk', label: 'Mesa' },
  { key: 'setup', label: 'Ajustes' },
  { key: 'overlay', label: 'Overlay & Dock' },
  { key: 'history', label: 'Histórico' },
  { key: 'activity', label: 'Atividade' },
  { key: 'help', label: 'Ajuda' },
]

export function Nav({
  view,
  onView,
  onShowPlayer,
  showListen,
  paidCount,
}: {
  view: ViewKey
  onView: (view: ViewKey) => void
  onShowPlayer: () => void
  showListen: boolean
  paidCount: number
}) {
  const views = showListen
    ? [...VIEWS.slice(0, 1), { key: 'listen' as const, label: 'Ouvir Juntos' }, ...VIEWS.slice(1)]
    : VIEWS
  return (
    <nav className={s.nav} aria-label="Seções">
      {views.map((item) => (
        <button
          key={item.key}
          type="button"
          className={cx(s.navItem, view === item.key && s.navItemActive)}
          aria-current={view === item.key ? 'page' : undefined}
          onClick={() => onView(item.key)}
        >
          {item.label}
          {item.key === 'desk' && paidCount > 0 ? (
            <span className={s.navBadge}>{paidCount}</span>
          ) : null}
        </button>
      ))}
      <span className={s.navSpacer} />
      <button type="button" className={s.navItem} onClick={onShowPlayer}>
        Player &#8599;
      </button>
    </nav>
  )
}

type Banner = {
  id: string
  tone: 'info' | 'warn' | 'error'
  title: string
  detail?: string
  link?: { label: string; href: string }
  actions?: Array<{ label: string; primary?: boolean; busy?: boolean; run: () => void }>
  dismiss?: () => void
}

export function AlertStack({ store, state }: { store: AppStore; state: AppState }) {
  const banners: Banner[] = []

  if (state.update) {
    const installing = store.busyAction === 'install-update'
    const releaseUrl = state.update.releaseUrl
    const safeReleaseLink =
      releaseUrl && (releaseUrl.startsWith('https://') || releaseUrl.startsWith('http://'))
        ? { label: releaseUrl, href: releaseUrl }
        : undefined

    banners.push(
      state.update.rolledBack
        ? {
            id: 'update',
            tone: 'warn',
            title: `Nova versão ${state.update.version} disponível`,
            detail:
              'Esta versão não iniciou da última vez neste PC e não será instalada automaticamente.',
            link: safeReleaseLink,
          }
        : store.updateError
          ? {
              id: 'update',
              tone: 'error',
              title: `Nova versão ${state.update.version} disponível`,
              detail: store.updateError,
              link: safeReleaseLink,
              actions: [
                {
                  label: installing ? 'Atualizando…' : 'Atualizar agora',
                  primary: true,
                  busy: installing,
                  run: () => void store.installUpdate(),
                },
              ],
            }
          : {
              id: 'update',
              tone: 'info',
              title: `Nova versão ${state.update.version} disponível`,
              detail: 'Clique em Atualizar agora. Seus ajustes e a fila são mantidos.',
              actions: [
                {
                  label: installing ? 'Atualizando…' : 'Atualizar agora',
                  primary: true,
                  busy: installing,
                  run: () => void store.installUpdate(),
                },
              ],
            },
    )
  }

  for (const alert of state.alerts) {
    banners.push({
      id: alert.id,
      tone: alert.tone,
      title: alert.title,
      detail: alert.detail,
      actions:
        alert.action?.kind === 'reportProblem'
          ? [{ label: 'Gerar relatório', run: () => void store.reportProblem(alert.id) }]
          : undefined,
      dismiss: () => void store.dismissAlert(alert.id),
    })
  }

  if (state.storage.warning) {
    banners.push({ id: 'storage', tone: 'warn', title: state.storage.warning })
  }
  if (state.botStatus.state === 'error' && state.botStatus.detail) {
    banners.push({
      id: 'chat',
      tone: 'error',
      title: 'Chat desconectado',
      detail: state.botStatus.detail,
      actions: [{ label: 'Abrir ajustes', run: () => store.setView('setup') }],
    })
  }
  if (state.probe.lastError) {
    banners.push({ id: 'probe', tone: 'warn', title: state.probe.lastError })
  }

  if (!banners.length) {
    return null
  }

  return (
    <div className={s.alerts} role="status">
      {banners.map((banner) => (
        <div
          key={banner.id}
          className={cx(
            s.alert,
            banner.tone === 'warn' && s.alertWarn,
            banner.tone === 'error' && s.alertError,
          )}
        >
          <div className={s.alertText}>
            <span className={s.alertTitle}>{banner.title}</span>
            {banner.detail ? <span className={s.alertDetail}>{banner.detail}</span> : null}
            {banner.link ? (
              <span className={s.alertDetail}>
                Release:{' '}
                <a
                  href={banner.link.href}
                  target="_blank"
                  rel="noreferrer"
                  style={{ color: 'inherit', textDecoration: 'underline', wordBreak: 'break-all' }}
                >
                  {banner.link.label}
                </a>
              </span>
            ) : null}
          </div>
          <div className={s.alertActions}>
            {banner.actions?.map((action) => (
              <button
                key={action.label}
                type="button"
                className={cx(s.btn, s.btnSmall, action.primary && s.btnPrimary)}
                disabled={action.busy}
                onClick={action.run}
              >
                {action.label}
              </button>
            ))}
            {banner.dismiss ? (
              <button
                type="button"
                className={s.removeBtn}
                aria-label="Dispensar"
                onClick={banner.dismiss}
              >
                <CloseIcon />
              </button>
            ) : null}
          </div>
        </div>
      ))}
    </div>
  )
}
