import React, { useCallback, useEffect, useState } from "react";
import { clsx } from "clsx";
import { Check, Copy, KeyRound, X } from "lucide-react";
import type { IIngestToken } from "../types";
import type { CopyTextCallback, ITokensDialogProps } from "./types";
import { IconWrapper } from "./IconWrapper";
import { formatRelativeTime } from "../utils/agentUtils";

const LABEL_MAX_LENGTH = 64;
const NOW_REFRESH_INTERVAL_MS = 30_000;

type LoadState = "loading" | "ready" | "error";
type CopyState = "idle" | "copied" | "failed";

interface IRevealedSecret {
  label: string;
  secret: string;
}

interface IRevokeError {
  id: string;
  message: string;
}

const copyToClipboard: CopyTextCallback = async (text) => {
  if (typeof navigator === "undefined" || !navigator.clipboard) {
    throw new Error("Clipboard API unavailable");
  }
  await navigator.clipboard.writeText(text);
};

export function TokensDialog({
  api,
  onClose,
  copyText = copyToClipboard,
  now: fixedNow,
}: ITokensDialogProps): React.JSX.Element {
  const [tokens, setTokens] = useState<IIngestToken[]>([]);
  const [loadState, setLoadState] = useState<LoadState>("loading");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [label, setLabel] = useState("");
  const [isCreating, setIsCreating] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);
  const [revealedSecret, setRevealedSecret] = useState<IRevealedSecret | null>(null);
  const [copyState, setCopyState] = useState<CopyState>("idle");
  const [confirmingId, setConfirmingId] = useState<string | null>(null);
  const [revokingId, setRevokingId] = useState<string | null>(null);
  const [revokeError, setRevokeError] = useState<IRevokeError | null>(null);
  const [tickNow, setTickNow] = useState<number>(() => Date.now());
  const [isConfirmingClose, setIsConfirmingClose] = useState(false);
  const now = fixedNow ?? tickNow;
  const isSecretShowing = revealedSecret !== null;

  // While the one-time secret is showing, closing would discard its only copy:
  // Escape and backdrop clicks are ignored, and explicit close buttons ask first.
  const requestClose = useCallback(() => {
    if (isSecretShowing) {
      setIsConfirmingClose(true);
      return;
    }
    onClose();
  }, [isSecretShowing, onClose]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") {
        return;
      }
      if (isConfirmingClose) {
        setIsConfirmingClose(false);
        return;
      }
      if (!isSecretShowing) {
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [isConfirmingClose, isSecretShowing, onClose]);

  useEffect(() => {
    if (fixedNow !== undefined) {
      return;
    }
    const timer = setInterval(() => setTickNow(Date.now()), NOW_REFRESH_INTERVAL_MS);
    return () => {
      clearInterval(timer);
    };
  }, [fixedNow]);

  useEffect(() => {
    let isCancelled = false;
    void api.listTokens().then((result) => {
      if (isCancelled) {
        return;
      }
      if (result.ok) {
        setTokens(result.value);
        setLoadState("ready");
      } else {
        setLoadError(result.error);
        setLoadState("error");
      }
    });
    return () => {
      isCancelled = true;
    };
  }, [api, loadAttempt]);

  const handleRetry = useCallback(() => {
    setLoadState("loading");
    setLoadError(null);
    setLoadAttempt((attempt) => attempt + 1);
  }, []);

  const trimmedLabel = label.trim();
  const canCreate = trimmedLabel.length > 0 && !isCreating;

  const handleCreate = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!canCreate) {
      return;
    }
    setIsCreating(true);
    setCreateError(null);
    const result = await api.createToken(trimmedLabel);
    setIsCreating(false);
    if (!result.ok) {
      setCreateError(result.error);
      return;
    }
    setTokens((current) => [result.value.token, ...current.filter((token) => token.id !== result.value.token.id)]);
    setLoadState("ready");
    setRevealedSecret({ label: result.value.token.label, secret: result.value.secret });
    setCopyState("idle");
    setLabel("");
    setTickNow(Date.now());
  };

  const handleCopy = async () => {
    if (!revealedSecret) {
      return;
    }
    try {
      await copyText(revealedSecret.secret);
      setCopyState("copied");
    } catch {
      setCopyState("failed");
    }
  };

  const handleRevoke = async (id: string) => {
    setRevokingId(id);
    setRevokeError(null);
    const result = await api.revokeToken(id);
    setRevokingId(null);
    setConfirmingId(null);
    if (!result.ok) {
      setRevokeError({ id, message: result.error });
      return;
    }
    setTokens((current) => current.map((token) => (token.id === result.value.id ? result.value : token)));
  };

  return (
    <div
      data-testid="TokensDialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="TokensDialog--title"
      aria-describedby="TokensDialog--description"
      className="fixed inset-0 bg-slate-950/80 backdrop-blur-sm z-50 flex items-center justify-center p-4 overflow-y-auto"
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          if (!isSecretShowing) {
            onClose();
          }
        }
      }}
    >
      <div className="relative w-full max-w-2xl bg-slate-900 border border-slate-800 rounded-2xl shadow-2xl overflow-hidden font-sans my-8">
        <div
          data-testid="TokensDialog--header"
          className="flex items-center justify-between gap-4 p-5 border-b border-slate-800 bg-slate-900/80"
        >
          <div className="flex items-center gap-2.5">
            <IconWrapper size="lg" tone="primary">
              <KeyRound size={20} aria-hidden="true" />
            </IconWrapper>
            <div>
              <h2
                id="TokensDialog--title"
                data-testid="TokensDialog--title"
                className="text-base font-bold text-slate-100"
              >
                Ingest tokens
              </h2>
              <p id="TokensDialog--description" className="text-xs text-slate-400">
                Give each machine its own token so a leaked one can be revoked alone.
              </p>
            </div>
          </div>

          <button
            type="button"
            aria-label="Close tokens dialog"
            data-testid="TokensDialog--close-button"
            onClick={requestClose}
            className="p-1.5 rounded-lg hover:bg-slate-800 text-slate-400 hover:text-slate-200 transition-colors cursor-pointer"
          >
            <IconWrapper size="lg">
              <X size={20} aria-hidden="true" />
            </IconWrapper>
          </button>
        </div>

        <div
          data-testid="TokensDialog--content"
          className="p-5 space-y-5 max-h-[70vh] overflow-y-auto text-xs text-slate-300"
        >
          <form data-testid="TokensDialog--create-form" onSubmit={handleCreate} className="space-y-2">
            <label htmlFor="TokensDialog--label-input" className="block text-xs font-semibold text-slate-300">
              Machine label
            </label>
            <div className="flex flex-col sm:flex-row gap-2">
              <input
                id="TokensDialog--label-input"
                data-testid="TokensDialog--label-input"
                type="text"
                value={label}
                maxLength={LABEL_MAX_LENGTH}
                placeholder="e.g. devbox"
                autoComplete="off"
                onChange={(event) => {
                  setLabel(event.target.value);
                  setCreateError(null);
                }}
                className="flex-1 min-w-0 px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-slate-100 placeholder:text-slate-500 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
              />
              <button
                type="submit"
                data-testid="TokensDialog--create-button"
                disabled={!canCreate}
                className="px-4 py-2 rounded-lg bg-blue-600 hover:bg-blue-500 text-white font-medium transition-colors cursor-pointer disabled:cursor-not-allowed disabled:bg-slate-800 disabled:text-slate-400"
              >
                {isCreating ? "Creating…" : "Create token"}
              </button>
            </div>
            {createError && (
              <p
                role="alert"
                data-testid="TokensDialog--create-error"
                data-callout-type="warning"
                className="px-3 py-2 rounded-lg bg-amber-950/40 border border-amber-800/60 text-amber-200"
              >
                {createError}
              </p>
            )}
          </form>

          {revealedSecret && (
            <section
              data-testid="TokensDialog--secret"
              aria-labelledby="TokensDialog--secret-title"
              className="p-4 rounded-xl bg-slate-950/60 border border-blue-800/70 space-y-3"
            >
              <h3 id="TokensDialog--secret-title" className="text-sm font-semibold text-slate-100">
                Token for {revealedSecret.label}
              </h3>
              <p data-testid="TokensDialog--secret-note" className="text-slate-300">
                Copy this token now. It will not be shown again.
              </p>
              <div className="flex flex-col sm:flex-row gap-2">
                <textarea
                  data-testid="TokensDialog--secret-value"
                  aria-label={`Token secret for ${revealedSecret.label}`}
                  readOnly
                  rows={1}
                  spellCheck={false}
                  value={revealedSecret.secret}
                  onFocus={(event) => event.currentTarget.select()}
                  className="flex-1 min-w-0 px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 font-mono text-[11px] leading-4 text-slate-100 break-all resize-none field-sizing-content focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
                />
                <button
                  type="button"
                  data-testid="TokensDialog--copy-button"
                  onClick={handleCopy}
                  className="flex items-center justify-center gap-1.5 px-3 py-2 rounded-lg bg-slate-800 border border-slate-700 text-slate-200 hover:bg-slate-700 transition-colors cursor-pointer"
                >
                  <IconWrapper size="sm">
                    {copyState === "copied" ? (
                      <Check size={14} aria-hidden="true" />
                    ) : (
                      <Copy size={14} aria-hidden="true" />
                    )}
                  </IconWrapper>
                  <span>{copyState === "copied" ? "Copied" : "Copy"}</span>
                </button>
              </div>
              <div className="flex items-center justify-between gap-3">
                <p data-testid="TokensDialog--copy-status" aria-live="polite" className="text-blue-300">
                  {copyState === "copied" && "Copied to clipboard."}
                  {copyState === "failed" && (
                    <span className="text-amber-200">Copy failed. Select the token and copy it manually.</span>
                  )}
                </p>
                <button
                  type="button"
                  data-testid="TokensDialog--done-button"
                  onClick={() => {
                    setRevealedSecret(null);
                    setIsConfirmingClose(false);
                  }}
                  className="px-4 py-2 rounded-lg bg-blue-600 hover:bg-blue-500 text-white font-medium transition-colors cursor-pointer"
                >
                  Done
                </button>
              </div>
            </section>
          )}

          <section data-testid="TokensDialog--list-section" aria-labelledby="TokensDialog--list-title">
            <h3
              id="TokensDialog--list-title"
              className="text-xs font-bold uppercase tracking-wider text-slate-400 mb-3"
            >
              Tokens
            </h3>

            {loadState === "loading" && (
              <p data-testid="TokensDialog--loading" aria-live="polite" className="text-slate-400">
                Loading tokens…
              </p>
            )}

            {loadState === "error" && (
              <div
                data-testid="TokensDialog--load-error"
                className="flex items-center justify-between gap-3 px-3 py-2 rounded-lg bg-amber-950/40 border border-amber-800/60"
              >
                <p role="alert" data-callout-type="warning" className="text-amber-200">
                  {loadError}
                </p>
                <button
                  type="button"
                  data-testid="TokensDialog--retry-button"
                  onClick={handleRetry}
                  className="shrink-0 px-3 py-1.5 rounded-lg bg-slate-800 border border-slate-700 text-slate-200 hover:bg-slate-700 transition-colors cursor-pointer"
                >
                  Retry
                </button>
              </div>
            )}

            {loadState === "ready" && tokens.length === 0 && (
              <p
                data-testid="TokensDialog--empty"
                className="py-6 text-center rounded-xl border border-dashed border-slate-800 text-slate-400"
              >
                No tokens yet. Create one per machine.
              </p>
            )}

            {loadState === "ready" && tokens.length > 0 && (
              <ul data-testid="TokensDialog--list" className="space-y-2">
                {tokens.map((token) => {
                  const isRevoked = token.revokedAt !== null;
                  const isConfirming = confirmingId === token.id;
                  const isRevoking = revokingId === token.id;
                  return (
                    <li
                      key={token.id}
                      data-testid="TokensDialog--token"
                      data-token-id={token.id}
                      data-revoked={isRevoked ? "true" : "false"}
                      className={clsx(
                        "flex flex-col sm:flex-row sm:items-center gap-3 p-3 rounded-lg border",
                        isRevoked ? "bg-slate-950/20 border-slate-800/60" : "bg-slate-950/40 border-slate-800",
                      )}
                    >
                      <div className="flex-1 min-w-0">
                        <h4
                          data-testid="TokensDialog--token-label"
                          className={clsx(
                            "text-sm font-medium truncate",
                            isRevoked ? "text-slate-400" : "text-slate-100",
                          )}
                        >
                          {token.label}
                        </h4>
                        <p data-testid="TokensDialog--token-meta" className="text-[11px] text-slate-400 mt-0.5">
                          Created {formatRelativeTime(token.createdAt, now)}
                          {" · "}
                          Last used {token.lastUsedAt === null ? "Never" : formatRelativeTime(token.lastUsedAt, now)}
                          {token.revokedAt !== null && ` · Revoked ${formatRelativeTime(token.revokedAt, now)}`}
                        </p>
                        {revokeError?.id === token.id && (
                          <p
                            role="alert"
                            data-testid="TokensDialog--revoke-error"
                            data-callout-type="warning"
                            className="mt-2 px-2.5 py-1.5 rounded-md bg-amber-950/40 border border-amber-800/60 text-amber-200"
                          >
                            {revokeError.message}
                          </p>
                        )}
                      </div>

                      <div className="flex items-center gap-2 shrink-0">
                        <span
                          data-badge="token-status"
                          data-testid="TokensDialog--token-status"
                          className={clsx(
                            "px-2 py-0.5 rounded-full border text-[11px] font-semibold",
                            isRevoked
                              ? "bg-slate-800 border-slate-700 text-slate-300"
                              : "bg-blue-950/60 border-blue-800/70 text-blue-300",
                          )}
                        >
                          {isRevoked ? "Revoked" : "Active"}
                        </span>

                        {!isRevoked && !isConfirming && (
                          <button
                            type="button"
                            data-testid="TokensDialog--revoke-button"
                            aria-label={`Revoke ${token.label}`}
                            onClick={() => {
                              setRevokeError(null);
                              setConfirmingId(token.id);
                            }}
                            className="px-3 py-1.5 rounded-lg bg-slate-800 border border-slate-700 text-slate-200 hover:bg-slate-700 transition-colors cursor-pointer"
                          >
                            Revoke
                          </button>
                        )}

                        {!isRevoked && isConfirming && (
                          <>
                            <button
                              type="button"
                              data-testid="TokensDialog--confirm-revoke-button"
                              aria-label={`Confirm revoke ${token.label}`}
                              disabled={isRevoking}
                              onClick={() => void handleRevoke(token.id)}
                              className="px-3 py-1.5 rounded-lg bg-amber-950/50 border border-amber-700/70 text-amber-200 hover:bg-amber-900/50 transition-colors cursor-pointer disabled:cursor-wait"
                            >
                              {isRevoking ? "Revoking…" : "Confirm revoke"}
                            </button>
                            <button
                              type="button"
                              data-testid="TokensDialog--cancel-revoke-button"
                              aria-label={`Cancel revoking ${token.label}`}
                              disabled={isRevoking}
                              onClick={() => setConfirmingId(null)}
                              className="px-3 py-1.5 rounded-lg bg-slate-800 border border-slate-700 text-slate-200 hover:bg-slate-700 transition-colors cursor-pointer disabled:cursor-wait"
                            >
                              Cancel
                            </button>
                          </>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
        </div>

        <div
          data-testid="TokensDialog--footer"
          className="flex items-center justify-end px-5 py-4 border-t border-slate-800 bg-slate-900/90"
        >
          {isConfirmingClose ? (
            <div
              role="group"
              aria-labelledby="TokensDialog--close-confirm-text"
              data-testid="TokensDialog--close-confirm"
              className="flex flex-col sm:flex-row sm:items-center justify-end gap-3 w-full text-xs"
            >
              <p id="TokensDialog--close-confirm-text" className="text-amber-200 sm:mr-auto">
                Close without copying the token?
              </p>
              <div className="flex items-center justify-end gap-2">
                <button
                  type="button"
                  data-testid="TokensDialog--discard-token-button"
                  onClick={onClose}
                  className="px-4 py-2 rounded-lg bg-amber-950/50 border border-amber-700/70 text-amber-200 hover:bg-amber-900/50 font-medium transition-colors cursor-pointer"
                >
                  Discard token
                </button>
                <button
                  type="button"
                  autoFocus
                  data-testid="TokensDialog--keep-open-button"
                  onClick={() => setIsConfirmingClose(false)}
                  className="px-4 py-2 rounded-lg bg-blue-600 hover:bg-blue-500 text-white font-medium transition-colors cursor-pointer"
                >
                  Keep open
                </button>
              </div>
            </div>
          ) : (
            <button
              type="button"
              data-testid="TokensDialog--footer-close-button"
              onClick={requestClose}
              className="px-4 py-2 rounded-lg bg-slate-800 hover:bg-slate-700 border border-slate-700 text-slate-200 font-medium text-xs transition-colors cursor-pointer"
            >
              Close
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
