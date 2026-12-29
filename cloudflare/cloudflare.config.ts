import { bindings, defineConfig, exports } from 'cf/config'

export default defineConfig({
  worker: {
    name: 'nexo-sync',
    compatibilityDate: '2026-01-15',
    entrypoint: 'src/index.ts',
    observability: { enabled: false },
    env: {
      BOARDS: bindings.durableObject({ worker: 'nexo-sync', exportName: 'Workspace' }),
    },
    exports: {
      Workspace: exports.durableObject({ storage: 'sqlite' }),
    },
  },
})
