import { describe, expect, it } from 'vitest'
import { clampText, formatDuration, queueStatusLabel, queueSubline } from './utils'
import { sourceLabel, tierLabel } from './format'
import type { QueueItem } from './types'

describe('utils & format', () => {
  it('formats durations in minutes and seconds', () => {
    expect(formatDuration(245000)).toBe('4:05')
  })

  it('clamps long text with ascii ellipsis', () => {
    expect(clampText('abcdefghijklmnopqrstuvwxyz', 10)).toBe('abcdefg...')
  })

  it('builds a queue subline for matched tracks', () => {
    const item: QueueItem = {
      id: '1',
      requestedBy: 'viewer',
      query: 'human nature',
      submittedAt: '2026-01-01T00:00:00.000Z',
      source: 'dashboard',
      tier: 'normal',
      paidAmountLabel: null,
      explicitRestricted: false,
      resolution: 'matched',
      handoffState: 'pending-match',
      resolvedTrackUrl: 'https://music.apple.com',
      matchConfidence: 0.92,
      requiresManualReview: false,
      track: {
        id: 'track-1',
        title: 'Human Nature',
        artistName: 'Michael Jackson',
        albumName: 'Thriller',
        durationMs: 245000,
        url: 'https://music.apple.com',
        explicit: false,
      },
      dispatchedAt: null,
    }

    expect(queueSubline(item)).toBe('Thriller | 4:05 | 92% match')
    expect(queueStatusLabel(item)).toBe('Pendente')
  })

  it('flags explicit content restrictions clearly in pt-BR', () => {
    const item: QueueItem = {
      id: '2',
      requestedBy: 'viewer',
      query: 'humble',
      submittedAt: '2026-01-01T00:00:00.000Z',
      source: 'twitch',
      tier: 'sub-vip',
      paidAmountLabel: null,
      explicitRestricted: true,
      resolution: 'matched',
      handoffState: 'manual-review',
      resolvedTrackUrl: 'https://music.apple.com',
      matchConfidence: 0.98,
      requiresManualReview: true,
      track: {
        id: 'track-2',
        title: 'HUMBLE.',
        artistName: 'Kendrick Lamar',
        albumName: 'DAMN.',
        durationMs: 177000,
        url: 'https://music.apple.com',
        explicit: true,
      },
      dispatchedAt: null,
    }

    expect(queueSubline(item)).toContain('Restrita pela conta do Apple Music')
    expect(tierLabel('pix-gg')).toBe('PixGG')
    expect(tierLabel('bits')).toBe('Bits')
    expect(tierLabel('sub-vip')).toBe('Sub/VIP')
    expect(sourceLabel('channel-points')).toBe('Pontos do canal')
  })
})
