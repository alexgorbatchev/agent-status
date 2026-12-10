import type { ApiResult, ICreatedIngestToken, IIngestToken, IIngestTokensApi } from "../../types";

export interface IMockTokensApiOptions {
  tokens?: IIngestToken[];
  listErrors?: string[];
  createError?: string;
  revokeError?: string;
  isListPending?: boolean;
  secret: string;
  now: number;
}

export function createMockTokensApi({
  tokens: initialTokens = [],
  listErrors = [],
  createError,
  revokeError,
  isListPending = false,
  secret,
  now,
}: IMockTokensApiOptions): IIngestTokensApi {
  let tokens = [...initialTokens];
  const pendingListErrors = [...listErrors];
  let createdCount = 0;

  return {
    listTokens(): Promise<ApiResult<IIngestToken[]>> {
      if (isListPending) {
        return new Promise(() => {});
      }
      const error = pendingListErrors.shift();
      return Promise.resolve(error === undefined ? { ok: true, value: [...tokens] } : { ok: false, error });
    },
    createToken(label: string): Promise<ApiResult<ICreatedIngestToken>> {
      if (createError !== undefined) {
        return Promise.resolve({ ok: false, error: createError });
      }
      createdCount += 1;
      const token: IIngestToken = {
        id: `created${String(createdCount).padStart(9, "0")}`,
        label,
        createdAt: now,
        lastUsedAt: null,
        revokedAt: null,
      };
      tokens = [token, ...tokens];
      return Promise.resolve({ ok: true, value: { token, secret } });
    },
    revokeToken(id: string): Promise<ApiResult<IIngestToken>> {
      if (revokeError !== undefined) {
        return Promise.resolve({ ok: false, error: revokeError });
      }
      const existing = tokens.find((token) => token.id === id);
      if (!existing) {
        return Promise.resolve({ ok: false, error: "token not found" });
      }
      const revoked: IIngestToken = { ...existing, revokedAt: existing.revokedAt ?? now };
      tokens = tokens.map((token) => (token.id === id ? revoked : token));
      return Promise.resolve({ ok: true, value: revoked });
    },
  };
}
