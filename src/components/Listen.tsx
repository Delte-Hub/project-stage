import { useEffect, useRef, useState } from 'react'
import { APP_NAME } from '../branding'
import type { AppStore } from '../useAppStore'
import type { AppState } from '../types'
import s from '../ui.module.css'
import { cx } from '../format'

const CHANNEL_KEY = 'projectStage.listenChannel'

const PHASES = {
  off: { text: 'Desligado', tone: undefined },
  connecting: { text: 'Conectando', tone: s.statusWarn },
  waiting: { text: 'Aguardando música', tone: s.statusWarn },
  playing: { text: 'Ouvindo junto', tone: s.statusGood },
  error: { text: 'Precisa de atenção', tone: s.statusBad },
} as const

function readChannel() {
  try {
    return window.localStorage.getItem(CHANNEL_KEY) ?? ''
  } catch {
    return ''
  }
}

export function Listen({ store, state }: { store: AppStore; state: AppState }) {
  const listen = state.listen
  const on = listen.phase !== 'off'
  const [channel, setChannel] = useState(() => listen.channel || readChannel())
  const [offsetMs, setOffsetMs] = useState(listen.offsetMs)
  const phase = PHASES[listen.phase] ?? PHASES.off

  const sentOffset = useRef(listen.offsetMs)
  useEffect(() => {
    if (!on || offsetMs === sentOffset.current) {
      return
    }
    const timer = window.setTimeout(() => {
      sentOffset.current = offsetMs
      void store.setListenOffset(offsetMs)
    }, 350)
    return () => window.clearTimeout(timer)
  }, [offsetMs, on, store])

  const start = () => {
    try {
      window.localStorage.setItem(CHANNEL_KEY, channel.trim())
    } catch {
      // Storage indisponível
    }
    sentOffset.current = offsetMs
    void store.startListening(channel, offsetMs)
  }

  return (
    <div className={s.page}>
      <section className={s.section} aria-labelledby="listen-heading">
        <div className={s.sectionHead}>
          <span id="listen-heading" className={s.label}>
            Ouvir junto (!listen)
          </span>
          {on || listen.phase === 'error' ? <span className={cx(s.statusText, phase.tone)}>{phase.text}</span> : null}
        </div>
        <p className={s.hint}>
          Fazendo live em collab? Ouça a mesma música no mesmo instante: informe o canal onde o {APP_NAME} do host anuncia as músicas
          (<code>!listen</code> no chat diz qual é) e cada faixa tocará sincronizada no seu Apple Music. Seus pedidos aguardam na fila
          enquanto você ouve junto.
        </p>
        <div className={cx(s.card, s.cardPad)}>
          <div className={s.grid2}>
            <label className={s.field}>
              Canal
              <input
                className={s.input}
                value={channel}
                disabled={on}
                placeholder="canal"
                onChange={(event) => setChannel(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && !on && channel.trim()) {
                    start()
                  }
                }}
              />
            </label>
            <div className={s.field} style={{ justifyContent: 'flex-end' }}>
              {on ? (
                <button type="button" className={s.btn} onClick={() => void store.stopListening()}>
                  Parar de ouvir junto
                </button>
              ) : (
                <button
                  type="button"
                  className={cx(s.btn, s.btnPrimary)}
                  disabled={!channel.trim() || Boolean(store.busyAction)}
                  onClick={start}
                >
                  Começar a ouvir junto
                </button>
              )}
            </div>
          </div>
          {listen.detail ? <p className={cx(s.hint, listen.phase === 'error' && s.statusBad)}>{listen.detail}</p> : null}
          {on && listen.title ? (
            <div className={s.rowText}>
              <strong>{listen.title}</strong>
              <span>
                {listen.artist}
                {listen.requestedBy ? ` · pedido por @${listen.requestedBy}` : ''}
              </span>
            </div>
          ) : null}
        </div>
      </section>

      <section className={s.section} aria-labelledby="offset-heading">
        <span id="offset-heading" className={s.label}>
          Ajuste fino de sincronia
        </span>
        <div className={cx(s.card, s.cardPad)}>
          <label className={s.field}>
            {offsetMs === 0
              ? 'Sincronizado com o host'
              : `${(Math.abs(offsetMs) / 1000).toFixed(1)}s ${offsetMs > 0 ? 'depois' : 'antes'} do host`}
            <input
              className={s.range}
              type="range"
              min={-3000}
              max={3000}
              step={100}
              value={offsetMs}
              onChange={(event) => setOffsetMs(Number(event.target.value))}
              onDoubleClick={() => setOffsetMs(0)}
            />
          </label>
          <p className={s.hint}>
            Se a música estiver adiantada em relação à call, deslize para a direita; se atrasada, para a esquerda. Clique duas vezes para
            zerar.
          </p>
        </div>
      </section>
    </div>
  )
}
