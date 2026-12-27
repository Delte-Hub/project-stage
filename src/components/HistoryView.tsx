import { useCallback, useEffect, useState } from 'react'
import { STREAMER_NAME } from '../branding'
import { cx, originLabel } from '../format'
import {
  getHistory,
  getRanking,
  getRetrospective,
  saveRetrospectivePng,
  setRetrospectiveOverlay,
} from '../tauri'
import type {
  AppState,
  HistoryEntry,
  RankingRow,
  RequestOrigin,
  RetrospectiveReport,
} from '../types'
import s from '../ui.module.css'
import type { AppStore } from '../useAppStore'
import { formatRetroTitle, MONTHS_PT as MONTHS, renderCrystalCardPng } from './retroCard'

type SubTab = 'retro' | 'ranking' | 'history'

export function HistoryView({ store, state }: { store: AppStore; state: AppState }) {
  const now = new Date()
  const [tab, setTab] = useState<SubTab>('retro')
  const [retroKind, setRetroKind] = useState<'monthly' | 'annual'>('monthly')
  const [year, setYear] = useState(now.getFullYear())
  const [month, setMonth] = useState(now.getMonth() + 1)
  const [report, setReport] = useState<RetrospectiveReport | null>(null)
  const [ranking, setRanking] = useState<RankingRow[]>([])
  const [history, setHistory] = useState<HistoryEntry[]>([])
  const [search, setSearch] = useState('')
  const [originFilter, setOriginFilter] = useState<RequestOrigin | ''>('')
  const [exporting, setExporting] = useState(false)

  const loadRetro = useCallback(async () => {
    try {
      const data = await getRetrospective(retroKind, year, retroKind === 'monthly' ? month : null)
      setReport(data)
    } catch {
      /* ignore */
    }
  }, [retroKind, year, month])

  const loadRanking = useCallback(async () => {
    try {
      const data = await getRanking(null, null, 40)
      setRanking(data)
    } catch {
      /* ignore */
    }
  }, [])

  const loadHistory = useCallback(async () => {
    try {
      const data = await getHistory(search, originFilter || null, 150)
      setHistory(data)
    } catch {
      /* ignore */
    }
  }, [search, originFilter])

  useEffect(() => {
    void loadRetro()
  }, [loadRetro, state.historyCount])

  useEffect(() => {
    void loadRanking()
  }, [loadRanking, state.historyCount])

  useEffect(() => {
    void loadHistory()
  }, [loadHistory, state.historyCount])

  const exportCard = async () => {
    if (!report) return
    setExporting(true)
    try {
      const dataUrl = await renderCrystalCardPng(report)
      try {
        const savedPath = await saveRetrospectivePng(
          report.year,
          report.kind === 'monthly' ? (report.month ?? month) : null,
          dataUrl,
        )
        store.setNotice(`Card PNG salvo em: ${savedPath}`)
      } catch {
        const link = document.createElement('a')
        link.href = dataUrl
        const slug =
          report.kind === 'monthly'
            ? `retrospectiva-${STREAMER_NAME.toLowerCase()}-${report.year}-${String(report.month ?? 1).padStart(2, '0')}.png`
            : `retrospectiva-${STREAMER_NAME.toLowerCase()}-${report.year}.png`
        link.download = slug
        link.click()
        store.setNotice(`Card PNG exportado: ${slug}`)
      }
    } catch (error) {
      store.setNotice(error instanceof Error ? error.message : 'Falha ao gerar Card PNG.')
    } finally {
      setExporting(false)
    }
  }

  const [liveBusy, setLiveBusy] = useState(false)
  const retroUrl = `http://127.0.0.1:${state.settings.overlay.port}/retrospectiva`

  const toggleLiveRetro = async (visible: boolean) => {
    setLiveBusy(true)
    try {
      await setRetrospectiveOverlay(
        visible,
        retroKind,
        year,
        retroKind === 'monthly' ? month : null,
      )
      store.setNotice(
        visible
          ? 'Retrospectiva exibida na live (OBS /retrospectiva).'
          : 'Retrospectiva escondida da live.',
      )
    } catch (error) {
      store.setNotice(
        error instanceof Error ? error.message : 'Falha ao atualizar overlay de retrospectiva.',
      )
    } finally {
      setLiveBusy(false)
    }
  }

  const copyRetroUrl = async () => {
    try {
      await navigator.clipboard.writeText(retroUrl)
      store.setNotice(`URL copiada: ${retroUrl}`)
    } catch {
      store.setNotice(retroUrl)
    }
  }

  return (
    <div className={s.page}>
      <div className={s.sectionHead}>
        <div className={s.filters} role="group" aria-label="Estatísticas">
          <button
            type="button"
            className={cx(s.navItem, tab === 'retro' && s.navItemActive)}
            onClick={() => setTab('retro')}
          >
            Retrospectiva
          </button>
          <button
            type="button"
            className={cx(s.navItem, tab === 'ranking' && s.navItemActive)}
            onClick={() => setTab('ranking')}
          >
            Ranking
          </button>
          <button
            type="button"
            className={cx(s.navItem, tab === 'history' && s.navItemActive)}
            onClick={() => setTab('history')}
          >
            Histórico ({state.historyCount})
          </button>
        </div>
      </div>

      {tab === 'retro' && report ? (
        <section className={s.section}>
          <div className={cx(s.card, s.cardPad)}>
            <div className={s.retroToolbar}>
              <div className={s.filters}>
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, retroKind === 'monthly' && s.btnPrimary)}
                  onClick={() => setRetroKind('monthly')}
                >
                  Mensal
                </button>
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, retroKind === 'annual' && s.btnPrimary)}
                  onClick={() => setRetroKind('annual')}
                >
                  Anual
                </button>
              </div>
              <div className={s.filters}>
                <select
                  className={s.input}
                  value={year}
                  onChange={(event) => setYear(Number(event.target.value))}
                  aria-label="Ano"
                >
                  {(report.availableYears.length ? report.availableYears : [year]).map((y) => (
                    <option key={y} value={y}>
                      {y}
                    </option>
                  ))}
                </select>
                {retroKind === 'monthly' ? (
                  <select
                    className={s.input}
                    value={month}
                    onChange={(event) => setMonth(Number(event.target.value))}
                    aria-label="Mês"
                  >
                    {MONTHS.map((name, idx) => (
                      <option key={name} value={idx + 1}>
                        {name}
                      </option>
                    ))}
                  </select>
                ) : null}
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, s.btnPrimary)}
                  disabled={exporting}
                  onClick={() => void exportCard()}
                >
                  {exporting ? 'Gerando PNG…' : 'Exportar PNG'}
                </button>
                <button
                  type="button"
                  className={cx(
                    s.btn,
                    s.btnSmall,
                    state.retrospectiveOverlayVisible && s.btnPrimary,
                  )}
                  disabled={liveBusy}
                  onClick={() => void toggleLiveRetro(true)}
                >
                  Mostrar na live
                </button>
                <button
                  type="button"
                  className={cx(s.btn, s.btnSmall, s.btnGhost)}
                  disabled={liveBusy || !state.retrospectiveOverlayVisible}
                  onClick={() => void toggleLiveRetro(false)}
                >
                  Esconder
                </button>
              </div>
            </div>

            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '10px',
                marginTop: '10px',
                padding: '8px 12px',
                borderRadius: '10px',
                background: 'rgba(11, 15, 29, 0.55)',
                border: '1px solid rgba(201, 190, 255, 0.22)',
                fontSize: '12px',
              }}
            >
              <span className={s.hint}>
                OBS (Fonte Navegador): <code>{retroUrl}</code>
                {state.retrospectiveOverlayVisible ? ' · Visível na live' : ' · Escondido'}
              </span>
              <button
                type="button"
                className={cx(s.btn, s.btnSmall, s.btnGhost)}
                onClick={() => void copyRetroUrl()}
              >
                Copiar URL
              </button>
            </div>

            <h2 className={s.retroTitle}>
              {formatRetroTitle(report)} · {STREAMER_NAME}
            </h2>
            {!report.totalRequests || !report.topTracks.length ? (
              <p className={s.hint} style={{ margin: '8px 0 14px', fontSize: '14px' }}>
                Ainda sem músicas neste mês
              </p>
            ) : null}
            <div className={s.statGrid}>
              <div className={s.statCard}>
                <strong>{report.totalRequests}</strong>
                <span>Pedidos totais</span>
              </div>
              <div className={s.statCard}>
                <strong>{report.uniqueRequesters}</strong>
                <span>Viewers únicos</span>
              </div>
              <div className={s.statCard}>
                <strong>{report.uniqueTracks}</strong>
                <span>Músicas únicas</span>
              </div>
            </div>

            <div className={s.statGrid4}>
              <div className={s.statCard}>
                <strong>{report.origins.chat}</strong>
                <span>Chat</span>
              </div>
              <div className={s.statCard}>
                <strong>{report.origins.channelPoints}</strong>
                <span>Pontos do canal</span>
              </div>
              <div className={s.statCard}>
                <strong>{report.origins.pixgg}</strong>
                <span>PixGG</span>
              </div>
              <div className={s.statCard}>
                <strong>{report.origins.bits}</strong>
                <span>Bits</span>
              </div>
            </div>

            <div className={s.grid3}>
              <div className={s.miniPanel}>
                <span className={s.label}>Top Músicas</span>
                {report.topTracks.length ? (
                  <ol className={s.miniList}>
                    {report.topTracks.map((item) => (
                      <li key={item.label}>
                        <span>{item.label}</span>
                        <strong>{item.count}x</strong>
                      </li>
                    ))}
                  </ol>
                ) : (
                  <p className={s.hint}>Sem dados neste período.</p>
                )}
              </div>
              <div className={s.miniPanel}>
                <span className={s.label}>Top Artistas</span>
                {report.topArtists.length ? (
                  <ol className={s.miniList}>
                    {report.topArtists.map((item) => (
                      <li key={item.label}>
                        <span>{item.label}</span>
                        <strong>{item.count}x</strong>
                      </li>
                    ))}
                  </ol>
                ) : (
                  <p className={s.hint}>Sem dados neste período.</p>
                )}
              </div>
              <div className={s.miniPanel}>
                <span className={s.label}>Quem mais pediu</span>
                {report.topRequesters.length ? (
                  <ol className={s.miniList}>
                    {report.topRequesters.map((item) => (
                      <li key={item.label}>
                        <span>@{item.label}</span>
                        <strong>{item.count}x</strong>
                      </li>
                    ))}
                  </ol>
                ) : (
                  <p className={s.hint}>Sem dados neste período.</p>
                )}
              </div>
            </div>
          </div>
        </section>
      ) : null}

      {tab === 'ranking' ? (
        <section className={s.section}>
          <span className={s.label}>Ranking geral de quem mais pede</span>
          {ranking.length ? (
            <ul className={s.list}>
              {ranking.map((row, idx) => (
                <li key={row.requester} className={s.row}>
                  <span className={s.rowNum}>{idx + 1}</span>
                  <div className={s.rowMain}>
                    <div className={s.rowTitle}>@{row.requester}</div>
                    <div className={s.rowSub}>
                      Último pedido em {new Date(row.lastRequestedAt).toLocaleDateString('pt-BR')}
                    </div>
                  </div>
                  <span className={cx(s.chip, s.chipTwitch)}>{row.count} pedidos</span>
                </li>
              ))}
            </ul>
          ) : (
            <div className={cx(s.card, s.cardPad)}>
              <p className={s.hint}>Ainda não há pedidos registrados no histórico.</p>
            </div>
          )}
        </section>
      ) : null}

      {tab === 'history' ? (
        <section className={s.section}>
          <div className={s.inlineForm}>
            <input
              className={s.input}
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder="Buscar música, artista ou @viewer..."
            />
            <select
              className={s.input}
              style={{ maxWidth: 190 }}
              value={originFilter}
              onChange={(event) => setOriginFilter(event.target.value as RequestOrigin | '')}
              aria-label="Filtrar por origem"
            >
              <option value="">Todas as origens</option>
              <option value="chat">Chat</option>
              <option value="channel-points">Pontos do canal</option>
              <option value="pix-gg">PixGG</option>
              <option value="bits">Bits</option>
            </select>
          </div>

          {history.length ? (
            <ul className={s.list}>
              {history.map((entry) => (
                <li key={entry.id} className={s.row}>
                  <div className={s.rowMain}>
                    <div className={s.rowTitle}>{entry.title}</div>
                    <div className={s.rowSub}>
                      {entry.artist} · {new Date(entry.timestamp).toLocaleString('pt-BR')}
                    </div>
                  </div>
                  <div className={s.rowWho}>
                    <span className={s.rowWhoName}>@{entry.requestedBy}</span>
                    <span className={s.rowWhoMeta}>
                      {entry.paidAmountLabel || originLabel(entry.origin)}
                    </span>
                  </div>
                </li>
              ))}
            </ul>
          ) : (
            <div className={cx(s.card, s.cardPad)}>
              <p className={s.hint}>Nenhum pedido encontrado com esse filtro.</p>
            </div>
          )}
        </section>
      ) : null}
    </div>
  )
}
