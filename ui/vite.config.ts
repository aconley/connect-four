import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  // `npm run dev` serves the page itself and passes the WebSocket on to a
  // c4-server on its default port.
  server: { proxy: { "/ws": { target: "http://127.0.0.1:8080", ws: true } } },
  test: { environment: "jsdom" },
});
