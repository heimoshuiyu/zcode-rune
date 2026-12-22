// Standalone CJS entry for the packed ZCRPACK1 runtime.
// `scripts/bundle-runtime.mjs` compiles this file with ZCode's esbuild into
// bridge.cjs, bundling the bridge CLI (--demo/--live), ZCode services and the
// Chrome extension bridge server. ZCode native modules stay external and ship
// in the runtime pack's node_modules. Imports prefixed with `@zcode-root/` are
// resolved to ${ZCODE_ROOT} by the bundle-runtime esbuild alias.
const RUNTIME_ROOT = typeof __dirname === "string" ? __dirname : process.cwd();
(globalThis as Record<string, unknown>).__ZCODE_BUNDLED_ROOT__ = RUNTIME_ROOT;

async function main(): Promise<void> {
  const argv = process.argv.slice(2);
  const skipZcodeModules =
    argv.includes("--demo") || argv.includes("--help") || argv.includes("-h");
  if (!skipZcodeModules) {
    const [
      nodeMod,
      svcMod,
      credMod,
      v4,
      chromeExtMod,
      chromeExtBackendMod,
      providerFamilyDomainMigration,
      oauthProviderFamilySelectionRefresh,
    ] = await Promise.all([
      import("@zcode-root/packages/services/src/node.ts"),
      import("@zcode-root/packages/services/src/index.ts"),
      import("@zcode-root/packages/shared/src/credential-security/module.ts"),
      import("@zcode-root/packages/shared/src/zcode-protocol-v4/index.ts"),
      import("@zcode-root/packages/desktop/src/main/browserView/chromeExtension/chromeExtensionBridgeServer.ts"),
      import("@zcode-root/packages/desktop/src/main/browserView/chromeExtension/chromeExtensionBrowserBackend.ts"),
      import("@zcode-root/packages/ui/src/lib/providerFamilyDomainMigration.ts"),
      import("@zcode-root/packages/ui/src/root/oauthProviderFamilySelectionRefresh.ts"),
    ]);
    (globalThis as Record<string, unknown>).__ZCODE_BUNDLED_MODULES__ = {
      nodeMod,
      svcMod,
      credMod,
      v4,
      chromeExtMod,
      chromeExtBackendMod,
      authProviderHelpers: {
        ensureProviderFamilyDomainMigration:
          providerFamilyDomainMigration.ensureProviderFamilyDomainMigration,
        refreshRestoredOAuthProviderFamilyAfterStartup:
          oauthProviderFamilySelectionRefresh.refreshRestoredOAuthProviderFamilyAfterStartup,
        refreshLatestModelProviderFamilySelectionAfterLogin:
          oauthProviderFamilySelectionRefresh.refreshLatestModelProviderFamilySelectionAfterLogin,
      },
    };
  }
  await import("./index.mjs");
}

main().catch((error: unknown) => {
  try {
    const detail = error instanceof Error ? error.stack || error.message : String(error);
    process.stderr.write(`[bundle-entry] fatal: ${detail}\n`);
  } catch {
    /* ignore */
  }
  process.exit(1);
});
