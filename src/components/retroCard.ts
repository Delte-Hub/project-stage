import { APP_NAME, STREAMER_NAME } from '../branding'
import { fetchArtworkDataUrl } from '../tauri'
import type { RetrospectiveReport } from '../types'

export const MONTHS_PT = [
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

export function formatRetroTitle(report: RetrospectiveReport): string {
  if (report.kind === 'monthly' && report.month && report.month >= 1 && report.month <= 12) {
    return `Retrospectiva de ${MONTHS_PT[report.month - 1]} ${report.year}`
  }
  return `Retrospectiva ${report.year}`
}

async function loadImageForCanvas(url?: string | null): Promise<HTMLImageElement | null> {
  if (!url) return null
  let src: string | null = null
  if (url.startsWith('data:image/')) {
    src = url
  } else {
    try {
      src = await fetchArtworkDataUrl(url)
    } catch {
      src = null
    }
  }
  if (!src) return null
  return new Promise((resolve) => {
    const img = new Image()
    img.onload = () => resolve(img)
    img.onerror = () => resolve(null)
    img.src = src
  })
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

function drawRoundedImage(
  ctx: CanvasRenderingContext2D,
  img: HTMLImageElement | null,
  x: number,
  y: number,
  size: number,
  radius: number,
  borderColor: string,
) {
  ctx.save()
  drawRoundedRect(ctx, x, y, size, size, radius)
  ctx.clip()
  if (img) {
    ctx.drawImage(img, x, y, size, size)
  } else {
    const ph = ctx.createLinearGradient(x, y, x + size, y + size)
    ph.addColorStop(0, 'rgba(143, 168, 255, 0.34)')
    ph.addColorStop(1, 'rgba(255, 194, 236, 0.22)')
    ctx.fillStyle = ph
    ctx.fillRect(x, y, size, size)
    ctx.font = `800 ${Math.round(size * 0.4)}px Montserrat, sans-serif`
    ctx.fillStyle = '#8ff0ff'
    ctx.textAlign = 'center'
    ctx.textBaseline = 'middle'
    ctx.fillText('♪', x + size / 2, y + size / 2 + 2)
    ctx.textAlign = 'left'
    ctx.textBaseline = 'alphabetic'
  }
  ctx.restore()

  drawRoundedRect(ctx, x, y, size, size, radius)
  ctx.lineWidth = size > 100 ? 3 : 1.5
  ctx.strokeStyle = borderColor
  ctx.stroke()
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

function clipText(ctx: CanvasRenderingContext2D, text: string, maxWidth: number): string {
  if (ctx.measureText(text).width <= maxWidth) return text
  let end = text.length
  while (end > 1 && ctx.measureText(`${text.slice(0, end)}…`).width > maxWidth) {
    end -= 1
  }
  return `${text.slice(0, end)}…`
}

function drawRankingSection(
  ctx: CanvasRenderingContext2D,
  heading: string,
  items: Array<{
    primary: string
    secondary: string
    count: number
    image?: HTMLImageElement | null
    fallbackChar?: string
  }>,
  x: number,
  y: number,
  w: number,
  boxH = 320,
) {
  drawRoundedRect(ctx, x, y, w, boxH, 20)
  ctx.fillStyle = 'rgba(11, 15, 29, 0.72)'
  ctx.fill()
  ctx.lineWidth = 1.5
  ctx.strokeStyle = 'rgba(201, 190, 255, 0.28)'
  ctx.stroke()

  ctx.font = '800 18px Montserrat, sans-serif'
  ctx.fillStyle = '#c9beff'
  ctx.fillText(heading, x + 24, y + 38)

  if (!items.length) {
    ctx.font = '500 18px Montserrat, sans-serif'
    ctx.fillStyle = '#959cc9'
    ctx.fillText('Ainda sem dados neste período.', x + 24, y + 90)
    return y + boxH
  }

  items.slice(0, 5).forEach((item, idx) => {
    const rowY = y + 84 + idx * 48
    ctx.font = '800 20px Montserrat, sans-serif'
    ctx.fillStyle = '#8ff0ff'
    ctx.fillText(String(idx + 1), x + 22, rowY)

    // Circular avatar/artist image (32x32)
    const avSize = 32
    const avX = x + 50
    const avY = rowY - 23
    ctx.save()
    ctx.beginPath()
    ctx.arc(avX + avSize / 2, avY + avSize / 2, avSize / 2, 0, Math.PI * 2)
    ctx.closePath()
    ctx.clip()
    if (item.image) {
      ctx.drawImage(item.image, avX, avY, avSize, avSize)
    } else {
      const ph = ctx.createLinearGradient(avX, avY, avX + avSize, avY + avSize)
      ph.addColorStop(0, 'rgba(143, 168, 255, 0.36)')
      ph.addColorStop(1, 'rgba(255, 194, 236, 0.24)')
      ctx.fillStyle = ph
      ctx.fillRect(avX, avY, avSize, avSize)
      ctx.font = '800 14px Montserrat, sans-serif'
      ctx.fillStyle = '#8ff0ff'
      ctx.textAlign = 'center'
      ctx.textBaseline = 'middle'
      ctx.fillText(item.fallbackChar || '★', avX + avSize / 2, avY + avSize / 2 + 1)
      ctx.textAlign = 'left'
      ctx.textBaseline = 'alphabetic'
    }
    ctx.restore()
    ctx.beginPath()
    ctx.arc(avX + avSize / 2, avY + avSize / 2, avSize / 2, 0, Math.PI * 2)
    ctx.lineWidth = 1.5
    ctx.strokeStyle = 'rgba(143, 240, 255, 0.55)'
    ctx.stroke()

    const countText = `${item.count}x`
    ctx.font = '700 18px Montserrat, sans-serif'
    const countW = ctx.measureText(countText).width

    ctx.font = '700 18px Montserrat, sans-serif'
    ctx.fillStyle = '#f7f6ff'
    const textX = avX + avSize + 12
    const clipped = clipText(ctx, item.primary, w - (textX - x) - 34 - countW)
    ctx.fillText(clipped, textX, rowY)

    ctx.font = '700 18px Montserrat, sans-serif'
    ctx.fillStyle = '#c9beff'
    ctx.fillText(countText, x + w - 22 - countW, rowY)
  })

  return y + boxH
}

export async function renderCrystalCardPng(report: RetrospectiveReport): Promise<string> {
  if (typeof document !== 'undefined' && document.fonts && document.fonts.ready) {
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

  // Ambient crystal glows
  const glow1 = ctx.createRadialGradient(900, 120, 10, 900, 120, 440)
  glow1.addColorStop(0, 'rgba(143, 168, 255, 0.28)')
  glow1.addColorStop(1, 'rgba(143, 168, 255, 0)')
  ctx.fillStyle = glow1
  ctx.fillRect(0, 0, width, height)

  const glow2 = ctx.createRadialGradient(140, 1200, 10, 140, 1200, 480)
  glow2.addColorStop(0, 'rgba(143, 240, 255, 0.18)')
  glow2.addColorStop(1, 'rgba(143, 240, 255, 0)')
  ctx.fillStyle = glow2
  ctx.fillRect(0, 0, width, height)

  // Outer iridescent glass card
  const irid = ctx.createLinearGradient(44, 44, width - 44, height - 44)
  irid.addColorStop(0, '#8ff0ff')
  irid.addColorStop(0.35, '#8fa8ff')
  irid.addColorStop(0.68, '#c9beff')
  irid.addColorStop(1, '#ffc2ec')

  drawRoundedRect(ctx, 44, 44, width - 88, height - 88, 34)
  ctx.fillStyle = 'rgba(18, 22, 40, 0.88)'
  ctx.fill()
  ctx.lineWidth = 3
  ctx.strokeStyle = irid
  ctx.stroke()

  // Crystal 4-point stars
  drawStar(ctx, width - 115, 118, 24, '#ffffff', '#8ff0ff')
  drawStar(ctx, width - 165, 162, 11, '#ffc2ec', '#c9beff')

  // Header
  const titleText = formatRetroTitle(report)
  ctx.font = '700 22px Montserrat, sans-serif'
  ctx.fillStyle = '#8ff0ff'
  ctx.fillText(`RETROSPECTIVA · ${STREAMER_NAME.toUpperCase()}`, 92, 118)

  ctx.font = '800 46px Montserrat, sans-serif'
  const titleGrad = ctx.createLinearGradient(92, 140, 860, 195)
  titleGrad.addColorStop(0, '#dffaff')
  titleGrad.addColorStop(0.5, '#f7f6ff')
  titleGrad.addColorStop(1, '#ffc2ec')
  ctx.fillStyle = titleGrad
  ctx.fillText(clipText(ctx, titleText, width - 260), 92, 178)

  ctx.font = '500 21px Montserrat, sans-serif'
  ctx.fillStyle = '#c3c8f2'
  ctx.fillText(
    `${report.totalRequests} pedidos · ${report.uniqueRequesters} viewers · ${report.uniqueTracks} músicas`,
    92,
    218,
  )

  // Divider
  ctx.fillStyle = irid
  ctx.fillRect(92, 244, width - 184, 2)

  // Empty month state
  if (!report.totalRequests || !report.topTracks.length) {
    drawRoundedRect(ctx, 92, 340, width - 184, 420, 26)
    ctx.fillStyle = 'rgba(11, 15, 29, 0.72)'
    ctx.fill()
    ctx.lineWidth = 1.5
    ctx.strokeStyle = 'rgba(201, 190, 255, 0.3)'
    ctx.stroke()

    ctx.font = '800 34px Montserrat, sans-serif'
    ctx.fillStyle = '#c9beff'
    ctx.textAlign = 'center'
    ctx.fillText('Ainda sem músicas neste mês', width / 2, 560)
    ctx.textAlign = 'left'

    ctx.font = '600 18px Montserrat, sans-serif'
    ctx.fillStyle = '#959cc9'
    ctx.fillText(`${STREAMER_NAME} · ${APP_NAME}`, 92, height - 80)
    return canvas.toDataURL('image/png')
  }

  // Preload up to 5 track, artist, and Twitch requester artworks safely (no CORS taint)
  const top5 = report.topTracks.slice(0, 5)
  const topArtists = report.topArtists.slice(0, 5)
  const topRequesters = report.topRequesters.slice(0, 5)
  const [artworks, artistArtworks, requesterArtworks] = await Promise.all([
    Promise.all(top5.map((t) => loadImageForCanvas(t.artworkUrl))),
    Promise.all(topArtists.map((a) => loadImageForCanvas(a.artworkUrl))),
    Promise.all(topRequesters.map((r) => loadImageForCanvas(r.artworkUrl))),
  ])

  // #1 Hero highlight card
  const hero = top5[0]
  const heroY = 272
  const heroH = 224
  drawRoundedRect(ctx, 92, heroY, width - 184, heroH, 24)
  const heroBg = ctx.createLinearGradient(92, heroY, width - 92, heroY + heroH)
  heroBg.addColorStop(0, 'rgba(143, 168, 255, 0.22)')
  heroBg.addColorStop(1, 'rgba(11, 15, 29, 0.84)')
  ctx.fillStyle = heroBg
  ctx.fill()
  ctx.lineWidth = 2
  ctx.strokeStyle = 'rgba(143, 240, 255, 0.5)'
  ctx.stroke()

  drawRoundedImage(ctx, artworks[0], 118, heroY + 24, 176, 18, '#8ff0ff')

  const heroTextX = 320
  const heroTextW = width - 92 - heroTextX - 28
  ctx.font = '800 18px Montserrat, sans-serif'
  ctx.fillStyle = '#ffc2ec'
  ctx.fillText('★ MÚSICA Nº 1 DO MÊS', heroTextX, heroY + 58)

  ctx.font = '800 34px Montserrat, sans-serif'
  ctx.fillStyle = '#f7f6ff'
  ctx.fillText(clipText(ctx, hero.label, heroTextW), heroTextX, heroY + 106)

  ctx.font = '600 22px Montserrat, sans-serif'
  ctx.fillStyle = '#c3c8f2'
  ctx.fillText(clipText(ctx, hero.secondary || 'Artista desconhecido', heroTextW), heroTextX, heroY + 144)

  const heroCountLabel = hero.count === 1 ? 'Tocada 1 vez' : `Tocada ${hero.count} vezes`
  ctx.font = '800 18px Montserrat, sans-serif'
  const pillW = Math.min(heroTextW, ctx.measureText(heroCountLabel).width + 36)
  drawRoundedRect(ctx, heroTextX, heroY + 162, pillW, 38, 19)
  const pillGrad = ctx.createLinearGradient(heroTextX, heroY + 162, heroTextX + pillW, heroY + 162)
  pillGrad.addColorStop(0, '#8ff0ff')
  pillGrad.addColorStop(1, '#c9beff')
  ctx.fillStyle = pillGrad
  ctx.fill()
  ctx.fillStyle = '#0b0f1d'
  ctx.fillText(heroCountLabel, heroTextX + 18, heroY + 187)

  // Top 5 Músicas with small thumbnails
  const top5Y = heroY + heroH + 22
  const top5H = 372
  drawRoundedRect(ctx, 92, top5Y, width - 184, top5H, 22)
  ctx.fillStyle = 'rgba(11, 15, 29, 0.74)'
  ctx.fill()
  ctx.lineWidth = 1.5
  ctx.strokeStyle = 'rgba(201, 190, 255, 0.28)'
  ctx.stroke()

  ctx.font = '800 18px Montserrat, sans-serif'
  ctx.fillStyle = '#c9beff'
  ctx.fillText('TOP 5 MÚSICAS', 118, top5Y + 38)

  top5.forEach((item, idx) => {
    const rowTop = top5Y + 56 + idx * 60
    ctx.font = '800 22px Montserrat, sans-serif'
    ctx.fillStyle = '#8ff0ff'
    ctx.fillText(String(idx + 1), 120, rowTop + 32)

    drawRoundedImage(ctx, artworks[idx], 154, rowTop + 4, 44, 8, 'rgba(201, 190, 255, 0.45)')

    const countText = `${item.count}x`
    ctx.font = '700 19px Montserrat, sans-serif'
    const countW = ctx.measureText(countText).width
    const maxTitleW = width - 184 - 160 - countW

    ctx.font = '700 20px Montserrat, sans-serif'
    ctx.fillStyle = '#f7f6ff'
    ctx.fillText(clipText(ctx, item.label, maxTitleW), 214, rowTop + 23)

    ctx.font = '500 16px Montserrat, sans-serif'
    ctx.fillStyle = '#c3c8f2'
    ctx.fillText(clipText(ctx, item.secondary || '', maxTitleW), 214, rowTop + 44)

    ctx.font = '700 19px Montserrat, sans-serif'
    ctx.fillStyle = '#c9beff'
    ctx.fillText(countText, width - 118 - countW, rowTop + 32)
  })

  // Top Artistas + Quem mais pediu side by side (with circular artist & Twitch avatars)
  const colsY = top5Y + top5H + 22
  const colW = (width - 184 - 22) / 2
  drawRankingSection(
    ctx,
    'TOP ARTISTAS',
    topArtists.map((a, idx) => ({
      primary: a.label,
      secondary: '',
      count: a.count,
      image: artistArtworks[idx],
      fallbackChar: '♪',
    })),
    92,
    colsY,
    colW,
    320,
  )
  drawRankingSection(
    ctx,
    'QUEM MAIS PEDIU',
    topRequesters.map((r, idx) => ({
      primary: `@${r.label}`,
      secondary: '',
      count: r.count,
      image: requesterArtworks[idx],
      fallbackChar: r.label.slice(0, 1).toUpperCase() || '@',
    })),
    92 + colW + 22,
    colsY,
    colW,
    320,
  )

  // Footer
  ctx.font = '600 18px Montserrat, sans-serif'
  ctx.fillStyle = '#959cc9'
  ctx.fillText(`${STREAMER_NAME} · ${APP_NAME}`, 92, height - 74)

  return canvas.toDataURL('image/png')
}
