import '@fontsource-variable/archivo/wdth.css';
import '@fontsource-variable/spline-sans-mono/wght.css';
import './styles/index.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { getApiKind } from './api';
import { TabletApp } from './features/tablet';
import { DetachedLive } from './features/live/DetachedLive';
import { isLiveWindow } from './features/live/windowMode';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {getApiKind() === 'remote' ? <TabletApp /> : isLiveWindow() ? <DetachedLive /> : <App />}
  </StrictMode>,
);
