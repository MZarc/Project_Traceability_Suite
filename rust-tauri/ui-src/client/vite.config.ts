import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// https://vitejs.dev/config/
export default defineConfig({
  base: './',
  plugins: [
    react(),
    tailwindcss(),
  ],
  server: {
    port: 5173,
    // The Tauri app loads this exact port in dev; fail loudly instead of
    // silently shifting to 5174 and serving a blank window.
    strictPort: true,
  }
})
