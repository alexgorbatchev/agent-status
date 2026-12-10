import type { ApiResult, ICreatedIngestToken, IIngestToken, IIngestTokensApi } from "../types";
import { DEFAULT_DEV_TOKEN, resolveApiBaseUrl } from "../utils/config";

export interface IFocusAgentResponse {
  ok: boolean;
  paneId?: string;
  workspaceId?: string;
  tabId?: string;
  error?: string;
}

export async function focusAgent(
  id: string,
  apiBaseUrl?: string,
  token: string = DEFAULT_DEV_TOKEN,
): Promise<IFocusAgentResponse> {
  const baseUrl = resolveApiBaseUrl(apiBaseUrl);
  try {
    const response = await fetch(`${baseUrl}/api/v1/agents/${encodeURIComponent(id)}/focus`, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${token}`,
      },
    });

    const data = (await response.json().catch(() => ({}))) as Record<string, unknown>;

    if (!response.ok) {
      const errorMessage =
        typeof data.error === "string" ? data.error : `HTTP ${response.status}: ${response.statusText}`;
      return {
        ok: false,
        error: errorMessage,
      };
    }

    return {
      ok: Boolean(data.ok),
      paneId: typeof data.paneId === "string" ? data.paneId : undefined,
      workspaceId: typeof data.workspaceId === "string" ? data.workspaceId : undefined,
      tabId: typeof data.tabId === "string" ? data.tabId : undefined,
    };
  } catch (error) {
    const message = error instanceof Error ? error.message : "Network error";
    return {
      ok: false,
      error: message,
    };
  }
}

export interface IAgentActionResponse {
  ok: boolean;
  error?: string;
}

export async function dismissCompletion(
  agentId: string,
  apiBaseUrl?: string,
  token: string = DEFAULT_DEV_TOKEN,
): Promise<IAgentActionResponse> {
  const baseUrl = resolveApiBaseUrl(apiBaseUrl);
  try {
    const response = await fetch(`${baseUrl}/api/v1/agents/${encodeURIComponent(agentId)}`, {
      method: "PATCH",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${token}`,
      },
      body: JSON.stringify({ dismissCompletion: true }),
    });

    const data = (await response.json().catch(() => ({}))) as Record<string, unknown>;

    if (!response.ok) {
      const errorMessage =
        typeof data.error === "string" ? data.error : `HTTP ${response.status}: ${response.statusText}`;
      return {
        ok: false,
        error: errorMessage,
      };
    }

    return {
      ok: true,
    };
  } catch (error) {
    const message = error instanceof Error ? error.message : "Network error";
    return {
      ok: false,
      error: message,
    };
  }
}

const INVALID_RESPONSE_ERROR = "invalid response from server";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNullableNumber(value: unknown): value is number | null {
  return value === null || typeof value === "number";
}

function parseIngestToken(value: unknown): IIngestToken | null {
  if (
    !isRecord(value) ||
    typeof value.id !== "string" ||
    typeof value.label !== "string" ||
    typeof value.createdAt !== "number" ||
    !isNullableNumber(value.lastUsedAt ?? null) ||
    !isNullableNumber(value.revokedAt ?? null)
  ) {
    return null;
  }
  return {
    id: value.id,
    label: value.label,
    createdAt: value.createdAt,
    lastUsedAt: typeof value.lastUsedAt === "number" ? value.lastUsedAt : null,
    revokedAt: typeof value.revokedAt === "number" ? value.revokedAt : null,
  };
}

function parseIngestTokenList(value: unknown): IIngestToken[] | null {
  if (!isRecord(value) || !Array.isArray(value.tokens)) {
    return null;
  }
  const tokens: IIngestToken[] = [];
  for (const entry of value.tokens) {
    const token = parseIngestToken(entry);
    if (!token) {
      return null;
    }
    tokens.push(token);
  }
  return tokens;
}

function parseCreatedIngestToken(value: unknown): ICreatedIngestToken | null {
  if (!isRecord(value) || typeof value.secret !== "string") {
    return null;
  }
  const token = parseIngestToken(value.token);
  return token ? { token, secret: value.secret } : null;
}

interface ITokenRequest<T> {
  path: string;
  method: "GET" | "POST" | "DELETE";
  body?: unknown;
  parse: (data: unknown) => T | null;
  apiBaseUrl?: string;
  token: string;
}

async function requestTokenEndpoint<T>({
  path,
  method,
  body,
  parse,
  apiBaseUrl,
  token,
}: ITokenRequest<T>): Promise<ApiResult<T>> {
  const baseUrl = resolveApiBaseUrl(apiBaseUrl);
  const headers: Record<string, string> = { Authorization: `Bearer ${token}` };
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  try {
    const response = await fetch(`${baseUrl}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const data: unknown = await response.json().catch(() => null);

    if (!response.ok) {
      const errorMessage =
        isRecord(data) && typeof data.error === "string"
          ? data.error
          : `HTTP ${response.status}: ${response.statusText}`;
      return { ok: false, error: errorMessage };
    }

    const value = parse(data);
    return value === null ? { ok: false, error: INVALID_RESPONSE_ERROR } : { ok: true, value };
  } catch (error) {
    const message = error instanceof Error ? error.message : "Network error";
    return { ok: false, error: message };
  }
}

export async function listIngestTokens(
  apiBaseUrl?: string,
  token: string = DEFAULT_DEV_TOKEN,
): Promise<ApiResult<IIngestToken[]>> {
  return requestTokenEndpoint({
    path: "/api/v1/tokens",
    method: "GET",
    parse: parseIngestTokenList,
    apiBaseUrl,
    token,
  });
}

export async function createIngestToken(
  label: string,
  apiBaseUrl?: string,
  token: string = DEFAULT_DEV_TOKEN,
): Promise<ApiResult<ICreatedIngestToken>> {
  return requestTokenEndpoint({
    path: "/api/v1/tokens",
    method: "POST",
    body: { label },
    parse: parseCreatedIngestToken,
    apiBaseUrl,
    token,
  });
}

export async function revokeIngestToken(
  id: string,
  apiBaseUrl?: string,
  token: string = DEFAULT_DEV_TOKEN,
): Promise<ApiResult<IIngestToken>> {
  return requestTokenEndpoint({
    path: `/api/v1/tokens/${encodeURIComponent(id)}`,
    method: "DELETE",
    parse: parseIngestToken,
    apiBaseUrl,
    token,
  });
}

export function createIngestTokensApi(apiBaseUrl?: string, token: string = DEFAULT_DEV_TOKEN): IIngestTokensApi {
  return {
    listTokens: () => listIngestTokens(apiBaseUrl, token),
    createToken: (label) => createIngestToken(label, apiBaseUrl, token),
    revokeToken: (id) => revokeIngestToken(id, apiBaseUrl, token),
  };
}

export async function setAgentVisibility(
  agentId: string,
  isHidden: boolean,
  apiBaseUrl?: string,
  token: string = DEFAULT_DEV_TOKEN,
): Promise<IAgentActionResponse> {
  const baseUrl = resolveApiBaseUrl(apiBaseUrl);
  try {
    const response = await fetch(`${baseUrl}/api/v1/agents/${encodeURIComponent(agentId)}`, {
      method: "PATCH",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${token}`,
      },
      body: JSON.stringify({ isHidden }),
    });

    const data = (await response.json().catch(() => ({}))) as Record<string, unknown>;

    if (!response.ok) {
      const errorMessage =
        typeof data.error === "string" ? data.error : `HTTP ${response.status}: ${response.statusText}`;
      return {
        ok: false,
        error: errorMessage,
      };
    }

    return {
      ok: true,
    };
  } catch (error) {
    const message = error instanceof Error ? error.message : "Network error";
    return {
      ok: false,
      error: message,
    };
  }
}
