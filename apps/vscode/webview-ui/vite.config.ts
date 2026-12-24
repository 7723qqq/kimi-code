import { resolve } from 'node:path';

import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

const webviewRoot = import.meta.dirname;

export default defineConfig({
  root: webviewRoot,
  base: './',
  plugins: [react(), tailwindcss()],
  publicDir: resolve(webviewRoot, 'public'),
  resolve: {
    alias: {
      '@': resolve(webviewRoot, './src'),
      shared: resolve(webviewRoot, '../shared'),
    },
  },
  define: {
    'process.env.NODE_ENV': '"production"',
  },
  build: {
    outDir: resolve(webviewRoot, '../dist'),
    emptyOutDir: false,
    assetsInlineLimit: 0,
    cssCodeSplit: false,
    rollupOptions: {
      input: resolve(webviewRoot, 'index.html'),
      output: {
        format: 'es',
        inlineDynamicImports: true,
        entryFileNames: 'webview.js',
        assetFileNames: (assetInfo) => {
          const name = assetInfo.names?.[0] ?? assetInfo.name ?? '';
          return name.endsWith('.css') ? 'webview.css' : 'assets/[name]-[hash][extname]';
        },
      },
    },
  },
});
