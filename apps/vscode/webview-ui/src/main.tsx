import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import App from './App';

function syncTheme() {
  const classes = document.body.classList;
  const isHighContrast = classes.contains('vscode-high-contrast');
  const isHighContrastLight = classes.contains('vscode-high-contrast-light');
  const isDark =
    !isHighContrastLight &&
    (classes.contains('vscode-dark') || isHighContrast);
  document.documentElement.classList.toggle('dark', isDark);
  document.documentElement.classList.toggle(
    'high-contrast',
    isHighContrast || isHighContrastLight,
  );
}

syncTheme();

const observer = new MutationObserver(syncTheme);
observer.observe(document.body, {
  attributes: true,
  attributeFilter: ['class'],
});

const container = document.querySelector('#root');

const queryClient = new QueryClient();

if (container) {
  createRoot(container).render(
    <StrictMode>
      <QueryClientProvider client={queryClient}>
        <App />
      </QueryClientProvider>
    </StrictMode>,
  );
}
