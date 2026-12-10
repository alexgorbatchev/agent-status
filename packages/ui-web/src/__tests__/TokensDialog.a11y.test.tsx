import { describe, it, expect } from "bun:test";
import React from "react";
import { TokensDialog } from "../components/TokensDialog";
import { formatA11yTree } from "../utils/a11ySnapshot";
import { createListOnlyTokensApi, mountComponent, setupMockDomEnvironment } from "./helpers";
import { fixture_ingestTokens } from "./fixtures";

const NOW = 1765400000000;
const noop = (): void => {};

describe("TokensDialog Semantic Accessibility Snapshots", () => {
  it("matches accessibility snapshot for active and revoked tokens", async () => {
    const { mockDoc, cleanup } = setupMockDomEnvironment();
    try {
      const api = createListOnlyTokensApi({ ok: true, value: fixture_ingestTokens });
      const { container, unmount } = await mountComponent(<TokensDialog api={api} onClose={noop} now={NOW} />, mockDoc);
      const tree = formatA11yTree(container);
      await unmount();

      expect(tree).toBe(
        [
          'Dialog: "Ingest tokens"',
          '  ├─ Heading: "Ingest tokens"',
          "  ├─ Button: [Close tokens dialog]",
          "  ├─ Button: [Create token]",
          '  ├─ Heading: "Tokens"',
          '  ├─ Heading: "devbox"',
          "  ├─ Badge: (Active)",
          "  ├─ Button: [Revoke devbox]",
          '  ├─ Heading: "old-laptop"',
          "  ├─ Badge: (Revoked)",
          "  └─ Button: [Close]",
        ].join("\n"),
      );
    } finally {
      cleanup();
    }
  });

  it("matches accessibility snapshot for the empty state", async () => {
    const { mockDoc, cleanup } = setupMockDomEnvironment();
    try {
      const api = createListOnlyTokensApi({ ok: true, value: [] });
      const { container, unmount } = await mountComponent(<TokensDialog api={api} onClose={noop} now={NOW} />, mockDoc);
      const tree = formatA11yTree(container);
      await unmount();

      expect(tree).toBe(
        [
          'Dialog: "Ingest tokens"',
          '  ├─ Heading: "Ingest tokens"',
          "  ├─ Button: [Close tokens dialog]",
          "  ├─ Button: [Create token]",
          '  ├─ Heading: "Tokens"',
          "  └─ Button: [Close]",
        ].join("\n"),
      );
    } finally {
      cleanup();
    }
  });

  it("matches accessibility snapshot for a load error with the API message", async () => {
    const { mockDoc, cleanup } = setupMockDomEnvironment();
    try {
      const api = createListOnlyTokensApi({ ok: false, error: "HTTP 502: Bad Gateway" });
      const { container, unmount } = await mountComponent(<TokensDialog api={api} onClose={noop} now={NOW} />, mockDoc);
      const tree = formatA11yTree(container);
      await unmount();

      expect(tree).toBe(
        [
          'Dialog: "Ingest tokens"',
          '  ├─ Heading: "Ingest tokens"',
          "  ├─ Button: [Close tokens dialog]",
          "  ├─ Button: [Create token]",
          '  ├─ Heading: "Tokens"',
          '  ├─ Callout (warning): "HTTP 502: Bad Gateway"',
          "  ├─ Button: [Retry]",
          "  └─ Button: [Close]",
        ].join("\n"),
      );
    } finally {
      cleanup();
    }
  });
});
