import { useCallback, useEffect, useState } from 'react'
import { APP_NAME, STREAMER_NAME } from '../branding'
import { cx, originLabel } from '../format'
import { getHistory, getRanking, getRetrospective } from '../tauri'
import type {
  AppState,
  HistoryEntry,
  RankingRow,
  RequestOrigin,
  RetrospectiveReport,
} from '../types'
import s from '../ui.module.css'
import type { AppStore } from '../useAppStore'

type SubTab = 'retro' | 'ranking' | 'history'

const MONTHS = [
  'Janeiro',
  'Fevereiro',
  'Março',
  'Abril',
  'Maio',
  'Junho',
  'Julho',
  'Agosto',
  'Setembro',
  'Outubro',
  'Novembro',
  'Dezembro',
]

async function renderCrystalCardPng(report: RetrospectiveReport): Promise<string> {
  if (document.fonts && document.fonts.ready) {
    await document.fonts.ready
  }
  const width = 1080
  const height = 1350
  const canvas = document.createElement('canvas')
  canvas.width = width
  canvas.height = height
  const ctx = canvas.getContext('2d')
  if (!ctx) {
    throw new Error('Canvas indisponível.')
  }

  // Midnight-blue gradient background (#121628 -> #0b0f1d)
  const bg = ctx.createLinearGradient(0, 0, width, height)
  bg.addColorStop(0, '#121628')
  bg.addColorStop(0.55, '#0e1222')
  bg.addColorStop(1, '#0b0f1d')
  ctx.fillStyle = bg
  ctx.fillRect(0, 0, width, height)

  // Subtle ambient crystal glows
  const glow1 = ctx.createRadialGradient(900, 120, 10, 900, 120, 420)
  glow1.addColorStop(0, 'rgba(143, 168, 255, 0.25)')
  glow1.addColorStop(1, 'rgba(143, 168, 255, 0)')
  ctx.fillStyle = glow1
  ctx.fillRect(0, 0, width, height)

  const glow2 = ctx.createRadialGradient(140, 1200, 10, 140, 1200, 460)
  glow2.addColorStop(0, 'rgba(143, 240, 255, 0.16)')
  glow2.addColorStop(1, 'rgba(143, 240, 255, 0)')
  ctx.fillStyle = glow2
  ctx.fillRect(0, 0, width, height)

  // Outer iridescent border
  const irid = ctx.createLinearGradient(44, 44, width - 44, height - 44)
  irid.addColorStop(0, '#8ff0ff')
  irid.addColorStop(0.35, '#8fa8ff')
  irid.addColorStop(0.68, '#c9beff')
  irid.addColorStop(1, '#ffc2ec')

  drawRoundedRect(ctx, 44, 44, width - 88, height - 88, 34)
  ctx.fillStyle = 'rgba(18, 22, 40, 0.84)'
  ctx.fill()
  ctx.lineWidth = 3
  ctx.strokeStyle = irid
  ctx.stroke()

  // 4-point star top right
  drawStar(ctx, width - 115, 118, 24, '#ffffff', '#8ff0ff')
  drawStar(ctx, width - 165, 162, 11, '#ffc2ec', '#c9beff')

  // Header
  ctx.font = '700 22px Montserrat, sans-serif'
  ctx.fillStyle = '#8ff0ff'
  ctx.fillText(`RETROSPECTIVA ${report.kind === 'monthly' ? 'MENSAL' : 'ANUAL'} · ${STREAMER_NAME.toUpperCase()}`, 92, 120)

  ctx.font = '800 54px Montserrat, sans-serif'
  const titleGrad = ctx.createLinearGradient(92, 150, 760, 200)
  titleGrad.addColorStop(0, '#dffaff')
  titleGrad.addColorStop(0.5, '#f7f6ff')
  titleGrad.addColorStop(1, '#ffc2ec')
  ctx.fillStyle = titleGrad
  ctx.fillText(report.periodLabel, 92, 186)

  ctx.font = '500 22px Montserrat, sans-serif'
  ctx.fillStyle = '#c3c8f2'
  ctx.fillText(
    `${report.totalRequests} pedidos · ${report.uniqueRequesters} viewers · ${report.uniqueTracks} músicas`,
    92,
    228,
  )

  // Divider
  ctx.fillStyle = irid
  ctx.fillRect(92, 258, width - 184, 2)

  // Origin breakdown pills (Chat, Pontos do canal, PixGG, Bits)
  const origins = [
    { label: 'Chat', value: report.origins.chat, color: '#8ff0ff' },
    { label: 'Pontos do canal', value: report.origins.channelPoints, color: '#c9beff' },
    { label: 'PixGG', value: report.origins.pixgg, color: '#ffc2ec' },
    { label: 'Bits', value: report.origins.bits, color: '#8fa8ff' },
  ]
  const cardW = (width - 184 - 36) / 4
  origins.forEach((orig, idx) => {
    const x = 92 + idx * (cardW + 12)
    drawRoundedRect(ctx, x, 286, cardW, 108, 18)
    ctx.fillStyle = 'rgba(11, 15, 29, 0.72)'
    ctx.fill()
    ctx.lineWidth = 1.5
    ctx.strokeStyle = 'rgba(201, 190, 255, 0.32)'
    ctx.stroke()

    ctx.font = '800 38px Montserrat, sans-serif'
    ctx.fillStyle = orig.color
    ctx.fillText(String(orig.value), x + 20, 344)

    ctx.font = '600 16px Montserrat, sans-serif'
    ctx.fillStyle = '#c3c8f2'
    ctx.fillText(orig.label, x + 20, 376)
  })

  // Top Músicas
  let y = 452
  y = drawRankingSection(
    ctx,
    'TOP MÚSICAS',
    report.topTracks.map((t) => ({ primary: t.label, secondary: t.secondary, count: t.count })),
    92,
    y,
    width - 184,
  )

  // Top Artistas + Top Viewers side by side
  const colW = (width - 184 - 24) / 2
  drawRankingSection(
    ctx,
    'TOP ARTISTAS',
    report.topArtists.map((a) => ({ primary: a.label, secondary: '', count: a.count })),
    92,
    y + 24,
    colW,
  )
  drawRankingSection(
    ctx,
    'QUEM MAIS PEDIU',
    report.topRequesters.map((r) => ({ primary: `@${r.label}`, secondary: '', count: r.count })),
    92 + colW + 24,
    y + 24,
    colW,
  )

  // Footer
  ctx.font = '600 18px Montserrat, sans-serif'
  ctx.fillStyle = '#959cc9'
  ctx.fillText(`${STREAMER_NAME} · ${APP_NAME}`, 92, height - 80)

  return canvas.toDataURL('image/png')
}

function drawRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) {
  ctx.beginPath()
  ctx.moveTo(x + r, y)
  ctx.arcTo(x + w, y, x + w, y + h, r)
  ctx.arcTo(x + w, y + h, x, y + h, r)
  ctx.arcTo(x, y + h, x, y, r)
  ctx.arcTo(x, y, x + w, y, r)
  ctx.closePath()
}

function drawStar(
  ctx: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  radius: number,
  colorA: string,
  colorB: string,
) {
  const grad = ctx.createLinearGradient(cx - radius, cy - radius, cx + radius, cy + radius)
  grad.addColorStop(0, colorA)
  grad.addColorStop(1, colorB)
  ctx.fillStyle = grad
  ctx.beginPath()
  ctx.moveTo(cx, cy - radius)
  ctx.quadraticCurveTo(cx + radius * 0.16, cy - radius * 0.16, cx + radius, cy)
  ctx.quadraticCurveTo(cx + radius * 0.16, cy + radius * 0.16, cx, cy + radius)
  ctx.quadraticCurveTo(cx - radius * 0.16, cy + radius * 0.16, cx - radius, cy)
  ctx.quadraticCurveTo(cx - radius * 0.16, cy - radius * 0.16, cx, cy - radius)
  ctx.closePath()
  ctx.fill()
}

function drawRankingSection(
  ctx: CanvasRenderingContext2D,
  heading: string,
  items: Array<{ primary: string; secondary: string; count: number }>,
  x: number,
  y: number,
  w: number,
) {
  const boxH = 356
  drawRoundedRect(ctx, x, y, w, boxH, 20)
  ctx.fillStyle = 'rgba(11, 15, 29, 0.72)'
  ctx.fill()
  ctx.lineWidth = 1.5
  ctx.strokeStyle = 'rgba(201, 190, 255, 0.28)'
  ctx.stroke()

  ctx.font = '700 18px Montserrat, sans-serif'
  ctx.fillStyle = '#c9beff'
  ctx.fillText(heading, x + 24, y + 40)

  if (!items.length) {
    ctx.font = '500 18px Montserrat, sans-serif'
    ctx.fillStyle = '#959cc9'
    ctx.fillText('Sem pedidos neste período.', x + 24, y + 92)
    return y + boxH
  }

  items.slice(0, 5).forEach((item, idx) => {
    const rowY = y + 88 + idx * 54
    ctx.font = '800 22px Montserrat, sans-serif'
    ctx.fillStyle = '#8ff0ff'
    ctx.fillText(String(idx + 1), x + 24, rowY)

    ctx.font = '700 20px Montserrat, sans-serif'
    ctx.fillStyle = '#f7f6ff'
    const maxChars = w > 500 ? 44 : 18
    const text =
      item.secondary && w > 500
        ? `${item.primary} — ${item.secondary}`
        : item.primary
    const clipped = text.length > maxChars ? `${text.slice(0, maxChars - 1)}…` : text
    ctx.fillText(clipped, x + 60, rowY)

    const countText = `${item.count}x`
    ctx.font = '700 18px Montserrat, sans-serif'
    ctx.fillStyle = '#c9beff'
    const countW = ctx.measureText(countText).width
    ctx.fillText(countText, x + w - 24 - countW, rowY)
  })

  return y + boxH
}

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
      const link = document.createElement('a')
      link.href = dataUrl
      const slug =
        report.kind === 'monthly'
          ? `retrospectiva-${STREAMER_NAME.toLowerCase()}-${report.year}-${String(report.month ?? 1).padStart(2, '0')}.png`
          : `retrospectiva-${STREAMER_NAME.toLowerCase()}-${report.year}.png`
      link.download = slug
      link.click()
      store.setNotice(`Card PNG exportado: ${slug}`)
    } catch (error) {
      store.setNotice(error instanceof Error ? error.message : 'Falha ao gerar Card PNG.')
    } finally {
      setExporting(false)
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
                  {exporting ? 'Gerando PNG…' : 'Baixar Card PNG'}
                </button>
              </div>
            </div>

            <h2 className={s.retroTitle}>
              {report.periodLabel} · {STREAMER_NAME}
            </h2>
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
