import { flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { setUpDemoVideo } from './browser/demoVideo.ts';
import { sampleRelease } from './testing/sampleRelease.ts';
import { LandingPage } from './ui/LandingPage.tsx';
import './styles/landing.css';

const params = new URLSearchParams(location.search);
const locale = params.get('lang') === 'en' ? 'en' : 'ja';
const release = params.get('release') === 'none' ? null : sampleRelease;

document.documentElement.lang = locale;
const root = document.getElementById('root');
if (!root) throw new Error('Missing preview root');
const preview = createRoot(root);
flushSync(() => preview.render(<LandingPage locale={locale} release={release} />));
setUpDemoVideo(root);
