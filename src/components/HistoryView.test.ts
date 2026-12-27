import { describe, expect, it, vi } from 'vitest'
import { formatRetroTitle, renderCrystalCardPng } from './retroCard'
import type { RetrospectiveReport } from '../types'

function mockCanvasContext() {
  const drawnTexts: string[] = []
  const gradient = { addColorStop: vi.fn() }
  const ctx = {
    createLinearGradient: vi.fn(() => gradient),
    createRadialGradient: vi.fn(() => gradient),
    fillRect: vi.fn(),
    beginPath: vi.fn(),
    moveTo: vi.fn(),
    arc: vi.fn(),
    arcTo: vi.fn(),
    quadraticCurveTo: vi.fn(),
    closePath: vi.fn(),
    fill: vi.fn(),
    stroke: vi.fn(),
    save: vi.fn(),
    restore: vi.fn(),
    clip: vi.fn(),
    drawImage: vi.fn(),
    fillText: vi.fn((text: string) => {
      drawnTexts.push(text)
    }),
    measureText: vi.fn((text: string) => ({ width: text.length * 10 })),
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    font: '',
    textAlign: 'left',
    textBaseline: 'alphabetic',
  }

  const fakeCanvas = {
    width: 0,
    height: 0,
    getContext: vi.fn(() => ctx),
    toDataURL: vi.fn(() => 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='),
  }

  vi.stubGlobal('document', {
    fonts: { ready: Promise.resolve() },
    createElement: vi.fn(() => fakeCanvas),
  })

  return { drawnTexts, fakeCanvas }
}

describe('Retrospectiva mensal estilo Spotify Wrapped (renderCrystalCardPng)', () => {
  it('renderiza card PNG completo para um mês com dados', async () => {
    const { drawnTexts } = mockCanvasContext()
    const report: RetrospectiveReport = {
      kind: 'monthly',
      year: 2026,
      month: 12,
      periodLabel: 'Dezembro de 2026',
      totalRequests: 42,
      uniqueRequesters: 15,
      uniqueTracks: 28,
      origins: { chat: 30, channelPoints: 6, pixgg: 4, bits: 2 },
      topTracks: [
        { label: 'Evidências', secondary: 'Chitãozinho & Xororó', count: 9, artworkUrl: null },
        { label: 'Starboy', secondary: 'The Weeknd', count: 6, artworkUrl: null },
        { label: 'Tempo Perdido', secondary: 'Legião Urbana', count: 5, artworkUrl: null },
        { label: 'Stay', secondary: 'Rihanna', count: 4, artworkUrl: null },
        { label: 'Bohemian Rhapsody', secondary: 'Queen', count: 3, artworkUrl: null },
      ],
      topArtists: [
        { label: 'Chitãozinho & Xororó', secondary: '', count: 9, artworkUrl: null },
        { label: 'The Weeknd', secondary: '', count: 8, artworkUrl: null },
      ],
      topRequesters: [
        { label: 'viewer_raiz', secondary: '', count: 12, artworkUrl: null },
        { label: 'mod_br', secondary: '', count: 7, artworkUrl: null },
      ],
      availableYears: [2026],
      availableMonths: ['2026-12'],
    }

    expect(formatRetroTitle(report)).toBe('Retrospectiva de Dezembro 2026')
    const dataUrl = await renderCrystalCardPng(report)
    expect(dataUrl.startsWith('data:image/png;base64,')).toBe(true)
    expect(drawnTexts).toContain('Retrospectiva de Dezembro 2026')
    expect(drawnTexts).toContain('★ MÚSICA Nº 1 DO MÊS')
    expect(drawnTexts).toContain('Evidências')
    expect(drawnTexts).toContain('Tocada 9 vezes')
    expect(drawnTexts).toContain('TOP 5 MÚSICAS')
    expect(drawnTexts).toContain('TOP ARTISTAS')
    expect(drawnTexts).toContain('QUEM MAIS PEDIU')
    expect(drawnTexts).toContain('@viewer_raiz')
  })

  it('renderiza card PNG sem quebrar para um mês vazio', async () => {
    const { drawnTexts } = mockCanvasContext()
    const emptyReport: RetrospectiveReport = {
      kind: 'monthly',
      year: 2026,
      month: 1,
      periodLabel: 'Janeiro de 2026',
      totalRequests: 0,
      uniqueRequesters: 0,
      uniqueTracks: 0,
      origins: { chat: 0, channelPoints: 0, pixgg: 0, bits: 0 },
      topTracks: [],
      topArtists: [],
      topRequesters: [],
      availableYears: [2026],
      availableMonths: ['2026-01'],
    }

    const dataUrl = await renderCrystalCardPng(emptyReport)
    expect(dataUrl.startsWith('data:image/png;base64,')).toBe(true)
    expect(drawnTexts).toContain('Retrospectiva de Janeiro 2026')
    expect(drawnTexts).toContain('Ainda sem músicas neste mês')
  })
})
