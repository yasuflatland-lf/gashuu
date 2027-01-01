import type { Localized, PlayerCopy } from '../../content/landing/types.ts';

export const PLAYER_COPY: Localized<PlayerCopy> = {
  ja: {
    play: '操作を見る',
    loading: '読み込み中',
    error: '動画を再生できませんでした。もう一度お試しください。',
    retry: 'もう一度試す',
    openVideo: '動画を開く',
  },
  en: {
    play: 'Watch demo',
    loading: 'Loading',
    error: 'The video could not play. Please try again.',
    retry: 'Try again',
    openVideo: 'Open video',
  },
};
