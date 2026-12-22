import path from 'node:path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

const gateway = 'http://127.0.0.1:8080';
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { '@': path.resolve(import.meta.dirname, './src') } },
  server: { port: 5173, proxy: { '/api': gateway, '/v1': gateway, '/healthz': gateway, '/readyz': gateway } },
  build: {
    outDir: 'dist', emptyOutDir: true, sourcemap: false,
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: 'react', test: /node_modules\/(react|react-dom)\// },
            { name: 'ui', test: /node_modules\/@heroui\// },
            { name: 'charts', test: /node_modules\/recharts\// },
            { name: 'icons', test: /node_modules\/lucide-react\// },
          ],
        },
      },
    },
  },
});
