import { defineConfig } from "@playwright/test";

// UI tests run the real frontend against the in-memory backend in src/dev/mock-ipc.ts.
export default defineConfig({
  testDir: "e2e",
  testMatch: "*.e2e.ts",
  fullyParallel: true,
  reporter: [["list"]],
  use: {
    baseURL: "http://127.0.0.1:4798",
    channel: "chrome",
    viewport: { width: 760, height: 640 },
    colorScheme: "dark",
  },
  webServer: {
    command: "pnpm exec vite --mode mock --port 4798 --strictPort --host 127.0.0.1",
    url: "http://127.0.0.1:4798",
    reuseExistingServer: false,
  },
});
