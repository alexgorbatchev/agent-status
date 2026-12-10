import { afterEach, describe, expect, it } from "bun:test";
import {
  createIngestToken,
  createIngestTokensApi,
  dismissCompletion,
  focusAgent,
  listIngestTokens,
  revokeIngestToken,
  setAgentVisibility,
} from "../api";

const ACTIVE_TOKEN_JSON = {
  id: "3f9c0a1b2c3d4e5f",
  label: "devbox",
  createdAt: 1765400000000,
  lastUsedAt: null,
  revokedAt: null,
};

const REVOKED_TOKEN_JSON = {
  id: "0b1c2d3e4f5a6b7c",
  label: "old-laptop",
  createdAt: 1765300000000,
  lastUsedAt: 1765350000000,
  revokedAt: 1765390000000,
};

interface IRecordedRequest {
  url: string;
  method: string | undefined;
  headers: HeadersInit | undefined;
  body: BodyInit | null | undefined;
}

function stubFetch(response: Response, requests: IRecordedRequest[] = []): void {
  globalThis.fetch = (async (url: FetchUrl, init?: FetchInit) => {
    requests.push({ url: String(url), method: init?.method, headers: init?.headers, body: init?.body });
    return response;
  }) as unknown as typeof fetch;
}

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
}

type FetchUrl = Parameters<typeof fetch>[0];
type FetchInit = Parameters<typeof fetch>[1];

describe("api service", () => {
  const originalFetch = globalThis.fetch;

  afterEach(() => {
    globalThis.fetch = originalFetch;
  });

  describe("focusAgent", () => {
    it("returns ok true with pane details on 200 response", async () => {
      globalThis.fetch = (async (url: FetchUrl, init?: FetchInit) => {
        expect(String(url)).toContain("/api/v1/agents/agent-123/focus");
        expect(init?.method).toBe("POST");
        expect(init?.headers).toEqual({
          Authorization: "Bearer dev-secret-token",
        });

        return new Response(
          JSON.stringify({
            ok: true,
            paneId: "w1:p1",
            workspaceId: "w1",
            tabId: "w1:t1",
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }) as unknown as typeof fetch;

      const result = await focusAgent("agent-123");
      expect(result.ok).toBe(true);
      expect(result.paneId).toBe("w1:p1");
      expect(result.workspaceId).toBe("w1");
      expect(result.tabId).toBe("w1:t1");
      expect(result.error).toBeUndefined();
    });

    it("returns error on non-ok HTTP response", async () => {
      globalThis.fetch = (async () => {
        return new Response(JSON.stringify({ error: "agent is exited" }), {
          status: 409,
          headers: { "Content-Type": "application/json" },
        });
      }) as unknown as typeof fetch;

      const result = await focusAgent("agent-exited");
      expect(result.ok).toBe(false);
      expect(result.error).toBe("agent is exited");
    });

    it("handles network failure gracefully", async () => {
      globalThis.fetch = (() => Promise.reject(new Error("Connection refused"))) as unknown as typeof fetch;

      const result = await focusAgent("agent-err");
      expect(result.ok).toBe(false);
      expect(result.error).toBe("Connection refused");
    });
  });

  describe("dismissCompletion", () => {
    it("sends PATCH with dismissCompletion: true on 200 response", async () => {
      globalThis.fetch = (async (url: FetchUrl, init?: FetchInit) => {
        expect(String(url)).toContain("/api/v1/agents/agent-123");
        expect(init?.method).toBe("PATCH");
        expect(init?.headers).toEqual({
          "Content-Type": "application/json",
          Authorization: "Bearer dev-secret-token",
        });
        expect(init?.body).toBe(JSON.stringify({ dismissCompletion: true }));

        return new Response(JSON.stringify({ ok: true }), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }) as unknown as typeof fetch;

      const result = await dismissCompletion("agent-123");
      expect(result.ok).toBe(true);
      expect(result.error).toBeUndefined();
    });

    it("returns error on non-ok HTTP response", async () => {
      globalThis.fetch = (async () => {
        return new Response(JSON.stringify({ error: "agent not found" }), {
          status: 404,
          headers: { "Content-Type": "application/json" },
        });
      }) as unknown as typeof fetch;

      const result = await dismissCompletion("non-existent");
      expect(result.ok).toBe(false);
      expect(result.error).toBe("agent not found");
    });

    it("returns status text error when response body is not json", async () => {
      globalThis.fetch = (async () => {
        return new Response("Internal Server Error", {
          status: 500,
          statusText: "Internal Server Error",
        });
      }) as unknown as typeof fetch;

      const result = await dismissCompletion("agent-err");
      expect(result.ok).toBe(false);
      expect(result.error).toBe("HTTP 500: Internal Server Error");
    });

    it("handles network failure gracefully", async () => {
      globalThis.fetch = (() => Promise.reject(new Error("Network offline"))) as unknown as typeof fetch;

      const result = await dismissCompletion("agent-err");
      expect(result.ok).toBe(false);
      expect(result.error).toBe("Network offline");
    });
  });

  describe("setAgentVisibility", () => {
    it("sends PATCH with isHidden on 200 response", async () => {
      globalThis.fetch = (async (url: FetchUrl, init?: FetchInit) => {
        expect(String(url)).toContain("/api/v1/agents/agent-123");
        expect(init?.method).toBe("PATCH");
        expect(init?.headers).toEqual({
          "Content-Type": "application/json",
          Authorization: "Bearer dev-secret-token",
        });
        expect(init?.body).toBe(JSON.stringify({ isHidden: true }));

        return new Response(JSON.stringify({ ok: true }), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }) as unknown as typeof fetch;

      const result = await setAgentVisibility("agent-123", true);
      expect(result.ok).toBe(true);
      expect(result.error).toBeUndefined();
    });

    it("returns error on non-ok HTTP response", async () => {
      globalThis.fetch = (async () => {
        return new Response(JSON.stringify({ error: "agent not found" }), {
          status: 404,
          headers: { "Content-Type": "application/json" },
        });
      }) as unknown as typeof fetch;

      const result = await setAgentVisibility("non-existent", false);
      expect(result.ok).toBe(false);
      expect(result.error).toBe("agent not found");
    });

    it("returns status text error when response body is not json", async () => {
      globalThis.fetch = (async () => {
        return new Response("Internal Server Error", {
          status: 500,
          statusText: "Internal Server Error",
        });
      }) as unknown as typeof fetch;

      const result = await setAgentVisibility("agent-err", true);
      expect(result.ok).toBe(false);
      expect(result.error).toBe("HTTP 500: Internal Server Error");
    });

    it("handles network failure gracefully", async () => {
      globalThis.fetch = (() => Promise.reject(new Error("Network offline"))) as unknown as typeof fetch;

      const result = await setAgentVisibility("agent-err", false);
      expect(result.ok).toBe(false);
      expect(result.error).toBe("Network offline");
    });
  });

  describe("listIngestTokens", () => {
    it("sends an authorized GET and returns parsed tokens", async () => {
      const requests: IRecordedRequest[] = [];
      stubFetch(
        jsonResponse({ tokens: [ACTIVE_TOKEN_JSON, { ...REVOKED_TOKEN_JSON, lastUsedAt: undefined }] }),
        requests,
      );

      const result = await listIngestTokens("http://api.test", "operator");

      expect(requests).toEqual([
        {
          url: "http://api.test/api/v1/tokens",
          method: "GET",
          headers: { Authorization: "Bearer operator" },
          body: undefined,
        },
      ]);
      expect(result).toEqual({
        ok: true,
        value: [ACTIVE_TOKEN_JSON, { ...REVOKED_TOKEN_JSON, lastUsedAt: null }],
      });
    });

    it("rejects a response whose tokens do not match the contract", async () => {
      stubFetch(jsonResponse({ tokens: [{ ...ACTIVE_TOKEN_JSON, createdAt: "yesterday" }] }));
      expect(await listIngestTokens()).toEqual({ ok: false, error: "invalid response from server" });

      stubFetch(jsonResponse({ tokens: [{ ...ACTIVE_TOKEN_JSON, revokedAt: "now" }] }));
      expect(await listIngestTokens()).toEqual({ ok: false, error: "invalid response from server" });

      stubFetch(jsonResponse([ACTIVE_TOKEN_JSON]));
      expect(await listIngestTokens()).toEqual({ ok: false, error: "invalid response from server" });
    });

    it("returns the API error message on a non-ok response", async () => {
      stubFetch(jsonResponse({ error: "unauthorized" }, 401));
      expect(await listIngestTokens()).toEqual({ ok: false, error: "unauthorized" });
    });

    it("falls back to the HTTP status when the error body is not JSON", async () => {
      stubFetch(new Response("upstream down", { status: 502, statusText: "Bad Gateway" }));
      expect(await listIngestTokens()).toEqual({ ok: false, error: "HTTP 502: Bad Gateway" });
    });

    it("reports network failures", async () => {
      globalThis.fetch = (() => Promise.reject(new Error("Connection refused"))) as unknown as typeof fetch;
      expect(await listIngestTokens()).toEqual({ ok: false, error: "Connection refused" });

      globalThis.fetch = (() => Promise.reject("offline")) as unknown as typeof fetch;
      expect(await listIngestTokens()).toEqual({ ok: false, error: "Network error" });
    });
  });

  describe("createIngestToken", () => {
    it("posts the label as JSON and returns the token with its one-time secret", async () => {
      const requests: IRecordedRequest[] = [];
      stubFetch(jsonResponse({ token: ACTIVE_TOKEN_JSON, secret: "ast_example" }, 201), requests);

      const result = await createIngestToken("devbox", "http://api.test", "operator");

      expect(requests).toEqual([
        {
          url: "http://api.test/api/v1/tokens",
          method: "POST",
          headers: { Authorization: "Bearer operator", "Content-Type": "application/json" },
          body: JSON.stringify({ label: "devbox" }),
        },
      ]);
      expect(result).toEqual({ ok: true, value: { token: ACTIVE_TOKEN_JSON, secret: "ast_example" } });
    });

    it("returns the validation error from the API", async () => {
      stubFetch(jsonResponse({ error: "label must be 1-64 characters" }, 400));
      expect(await createIngestToken("")).toEqual({ ok: false, error: "label must be 1-64 characters" });
    });

    it("rejects a created response without a secret or token", async () => {
      stubFetch(jsonResponse({ token: ACTIVE_TOKEN_JSON }, 201));
      expect(await createIngestToken("devbox")).toEqual({ ok: false, error: "invalid response from server" });

      stubFetch(jsonResponse({ token: null, secret: "ast_example" }, 201));
      expect(await createIngestToken("devbox")).toEqual({ ok: false, error: "invalid response from server" });
    });
  });

  describe("revokeIngestToken", () => {
    it("sends DELETE for the encoded id and returns the revoked token", async () => {
      const requests: IRecordedRequest[] = [];
      stubFetch(jsonResponse(REVOKED_TOKEN_JSON), requests);

      const result = await revokeIngestToken("a/b", "http://api.test", "operator");

      expect(requests).toEqual([
        {
          url: "http://api.test/api/v1/tokens/a%2Fb",
          method: "DELETE",
          headers: { Authorization: "Bearer operator" },
          body: undefined,
        },
      ]);
      expect(result).toEqual({ ok: true, value: REVOKED_TOKEN_JSON });
    });

    it("returns not found errors from the API", async () => {
      stubFetch(jsonResponse({ error: "token not found" }, 404));
      expect(await revokeIngestToken("missing")).toEqual({ ok: false, error: "token not found" });
    });
  });

  describe("createIngestTokensApi", () => {
    it("binds the base URL and credential to every token operation", async () => {
      const requests: IRecordedRequest[] = [];
      const api = createIngestTokensApi("http://api.test", "operator");

      stubFetch(jsonResponse({ tokens: [] }), requests);
      expect(await api.listTokens()).toEqual({ ok: true, value: [] });
      stubFetch(jsonResponse({ token: ACTIVE_TOKEN_JSON, secret: "ast_example" }, 201), requests);
      expect(await api.createToken("devbox")).toEqual({
        ok: true,
        value: { token: ACTIVE_TOKEN_JSON, secret: "ast_example" },
      });
      stubFetch(jsonResponse(REVOKED_TOKEN_JSON), requests);
      expect(await api.revokeToken(REVOKED_TOKEN_JSON.id)).toEqual({ ok: true, value: REVOKED_TOKEN_JSON });

      expect(requests.map((request) => `${request.method} ${request.url} ${JSON.stringify(request.headers)}`)).toEqual([
        'GET http://api.test/api/v1/tokens {"Authorization":"Bearer operator"}',
        'POST http://api.test/api/v1/tokens {"Authorization":"Bearer operator","Content-Type":"application/json"}',
        'DELETE http://api.test/api/v1/tokens/0b1c2d3e4f5a6b7c {"Authorization":"Bearer operator"}',
      ]);
    });

    it("uses the development credential by default", async () => {
      const requests: IRecordedRequest[] = [];
      stubFetch(jsonResponse({ tokens: [] }), requests);
      await createIngestTokensApi("http://api.test").listTokens();
      expect(requests[0]?.headers).toEqual({ Authorization: "Bearer dev-secret-token" });
    });
  });
});
