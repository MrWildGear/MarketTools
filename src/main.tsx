import './index.css';

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import React from 'react';
import ReactDOM from 'react-dom/client';

import { getCurrentWindow } from '@tauri-apps/api/window';
import App from './App';
import { PricePopup } from './components/PricePopup';

document.documentElement.classList.add('dark');

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 60 * 1000,
    },
  },
});

ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
  <React.StrictMode>
    <QueryClientProvider client={queryClient}>
      {getCurrentWindow().label === 'pip' ? <PricePopup /> : <App />}
    </QueryClientProvider>
  </React.StrictMode>
);
