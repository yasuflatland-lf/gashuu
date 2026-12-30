import '../styles/landing.css';
import { setUpDemoVideo } from './demoVideo.ts';
import { rememberLocaleChoice } from './rememberLocaleChoice.ts';

rememberLocaleChoice(document, () => window.localStorage);
setUpDemoVideo(document);
