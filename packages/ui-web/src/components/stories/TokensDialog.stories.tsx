import type { Meta, StoryObj } from "@storybook/react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import { TokensDialog } from "../TokensDialog";
import { createMockTokensApi } from "./helpers";
import {
  fixture_ingestTokenBuilder,
  fixture_ingestTokenDevbox,
  fixture_ingestTokenRevoked,
  fixture_ingestTokenSecret,
  fixture_tokensNow,
} from "./fixtures";

const meta: Meta<typeof TokensDialog> = {
  component: TokensDialog,
  title: "@agent-status/ui-web/components/TokensDialog",
  args: {
    now: fixture_tokensNow,
  },
};

export default meta;

type Story = StoryObj<typeof TokensDialog>;

const populatedTokens = [fixture_ingestTokenDevbox, fixture_ingestTokenBuilder, fixture_ingestTokenRevoked];

export const Empty: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({ secret: fixture_ingestTokenSecret, now: fixture_tokensNow }),
  },
  async play({ canvasElement, args }) {
    const dialog = within(canvasElement).getByRole("dialog", { name: "Ingest tokens" });
    const view = within(dialog);
    await expect(await view.findByText("No tokens yet. Create one per machine.")).toBeVisible();
    await expect(view.getByRole("button", { name: "Create token" })).toBeDisabled();

    await userEvent.type(view.getByLabelText("Machine label"), "   ");
    await expect(view.getByRole("button", { name: "Create token" })).toBeDisabled();

    await userEvent.click(view.getByRole("button", { name: "Close tokens dialog" }));
    await expect(args.onClose).toHaveBeenCalledTimes(1);
    await userEvent.keyboard("{Escape}");
    await expect(args.onClose).toHaveBeenCalledTimes(2);
  },
};

export const Loading: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({ isListPending: true, secret: fixture_ingestTokenSecret, now: fixture_tokensNow }),
  },
  async play({ canvasElement }) {
    const view = within(within(canvasElement).getByRole("dialog"));
    await expect(view.getByTestId("TokensDialog--loading")).toHaveTextContent("Loading tokens…");
    await expect(view.queryByTestId("TokensDialog--list")).toBeNull();
  },
};

export const WithTokens: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({ tokens: populatedTokens, secret: fixture_ingestTokenSecret, now: fixture_tokensNow }),
  },
  async play({ canvasElement, args }) {
    const view = within(within(canvasElement).getByRole("dialog"));
    const rows = await view.findAllByTestId("TokensDialog--token");
    await expect(rows).toHaveLength(3);

    const devbox = within(rows[0]);
    await expect(devbox.getByTestId("TokensDialog--token-label")).toHaveTextContent("devbox");
    await expect(devbox.getByTestId("TokensDialog--token-meta")).toHaveTextContent("Created 3d ago · Last used 4m ago");
    await expect(devbox.getByTestId("TokensDialog--token-status")).toHaveTextContent("Active");

    const builder = within(rows[1]);
    await expect(builder.getByTestId("TokensDialog--token-meta")).toHaveTextContent("Created 1d ago · Last used Never");

    const revoked = within(rows[2]);
    await expect(rows[2]).toHaveAttribute("data-revoked", "true");
    await expect(revoked.getByTestId("TokensDialog--token-status")).toHaveTextContent("Revoked");
    await expect(revoked.getByTestId("TokensDialog--token-meta")).toHaveTextContent(
      "Created 12d ago · Last used 9d ago · Revoked 2h ago",
    );
    await expect(revoked.queryByRole("button")).toBeNull();

    await userEvent.click(view.getByRole("button", { name: "Close" }));
    await expect(args.onClose).toHaveBeenCalledTimes(1);
  },
};

export const CreateAndReveal: Story = {
  args: {
    onClose: fn(),
    copyText: fn(async () => {}),
    api: createMockTokensApi({
      tokens: [fixture_ingestTokenRevoked],
      secret: fixture_ingestTokenSecret,
      now: fixture_tokensNow,
    }),
  },
  async play({ canvasElement, args }) {
    const view = within(within(canvasElement).getByRole("dialog"));
    await view.findByTestId("TokensDialog--list");

    await userEvent.type(view.getByLabelText("Machine label"), "  devbox  ");
    await userEvent.click(view.getByRole("button", { name: "Create token" }));

    const secret = await view.findByRole("textbox", { name: "Token secret for devbox" });
    await expect(secret).toHaveValue(fixture_ingestTokenSecret);
    await expect(view.getByTestId("TokensDialog--secret-note")).toHaveTextContent(
      "Copy this token now. It will not be shown again.",
    );
    await expect(view.getByLabelText("Machine label")).toHaveValue("");

    const rows = view.getAllByTestId("TokensDialog--token");
    await expect(rows).toHaveLength(2);
    await expect(within(rows[0]).getByTestId("TokensDialog--token-meta")).toHaveTextContent(
      "Created just now · Last used Never",
    );

    await userEvent.click(view.getByRole("button", { name: "Copy" }));
    await expect(args.copyText).toHaveBeenCalledWith(fixture_ingestTokenSecret);
    await expect(await view.findByRole("button", { name: "Copied" })).toBeVisible();
    await expect(view.getByTestId("TokensDialog--copy-status")).toHaveTextContent("Copied to clipboard.");
  },
};

export const SecretDismissed: Story = {
  args: {
    onClose: fn(),
    copyText: fn(async () => {
      throw new Error("denied");
    }),
    api: createMockTokensApi({ secret: fixture_ingestTokenSecret, now: fixture_tokensNow }),
  },
  async play({ canvasElement }) {
    const view = within(within(canvasElement).getByRole("dialog"));
    await view.findByText("No tokens yet. Create one per machine.");

    await userEvent.type(view.getByLabelText("Machine label"), "devbox{Enter}");
    await view.findByTestId("TokensDialog--secret");

    await userEvent.click(view.getByRole("button", { name: "Copy" }));
    await expect(await view.findByText("Copy failed. Select the token and copy it manually.")).toBeVisible();

    await userEvent.click(view.getByRole("button", { name: "Done" }));
    await waitFor(() => expect(view.queryByTestId("TokensDialog--secret")).toBeNull());
    await expect(view.queryByText(fixture_ingestTokenSecret)).toBeNull();
    await expect(view.getAllByTestId("TokensDialog--token")).toHaveLength(1);
  },
};

export const SecretCloseGuard: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({ secret: fixture_ingestTokenSecret, now: fixture_tokensNow }),
  },
  async play({ canvasElement, args }) {
    const dialog = within(canvasElement).getByRole("dialog");
    const view = within(dialog);
    await view.findByText("No tokens yet. Create one per machine.");
    await userEvent.type(view.getByLabelText("Machine label"), "devbox{Enter}");
    const secret = await view.findByRole("textbox", { name: "Token secret for devbox" });

    await userEvent.keyboard("{Escape}");
    await userEvent.pointer({ keys: "[MouseLeft]", target: dialog });
    await expect(args.onClose).not.toHaveBeenCalled();
    await expect(secret).toHaveValue(fixture_ingestTokenSecret);
    await expect(view.queryByTestId("TokensDialog--close-confirm")).toBeNull();

    await userEvent.click(view.getByRole("button", { name: "Close tokens dialog" }));
    const confirm = await view.findByTestId("TokensDialog--close-confirm");
    await expect(confirm).toHaveTextContent("Close without copying the token?");
    await expect(args.onClose).not.toHaveBeenCalled();
    await expect(view.getByRole("button", { name: "Keep open" })).toHaveFocus();

    await userEvent.click(view.getByRole("button", { name: "Keep open" }));
    await expect(view.queryByTestId("TokensDialog--close-confirm")).toBeNull();
    await expect(view.getByTestId("TokensDialog--secret")).toBeVisible();

    await userEvent.click(view.getByRole("button", { name: "Close" }));
    await view.findByTestId("TokensDialog--close-confirm");
    await userEvent.keyboard("{Escape}");
    await expect(view.queryByTestId("TokensDialog--close-confirm")).toBeNull();
    await expect(args.onClose).not.toHaveBeenCalled();

    await userEvent.click(view.getByRole("button", { name: "Close" }));
    await userEvent.click(await view.findByRole("button", { name: "Discard token" }));
    await expect(args.onClose).toHaveBeenCalledTimes(1);
  },
};

export const SecretDoneRestoresClose: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({ secret: fixture_ingestTokenSecret, now: fixture_tokensNow }),
  },
  async play({ canvasElement, args }) {
    const dialog = within(canvasElement).getByRole("dialog");
    const view = within(dialog);
    await view.findByText("No tokens yet. Create one per machine.");
    await userEvent.type(view.getByLabelText("Machine label"), "devbox{Enter}");
    await view.findByTestId("TokensDialog--secret");

    await userEvent.click(view.getByRole("button", { name: "Done" }));
    await waitFor(() => expect(view.queryByTestId("TokensDialog--secret")).toBeNull());
    await expect(view.queryByTestId("TokensDialog--close-confirm")).toBeNull();

    await userEvent.keyboard("{Escape}");
    await expect(args.onClose).toHaveBeenCalledTimes(1);
    await userEvent.pointer({ keys: "[MouseLeft]", target: dialog });
    await expect(args.onClose).toHaveBeenCalledTimes(2);
    await userEvent.click(view.getByRole("button", { name: "Close" }));
    await expect(args.onClose).toHaveBeenCalledTimes(3);
    await expect(view.queryByTestId("TokensDialog--close-confirm")).toBeNull();
  },
};

export const RevokeCancel: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({ tokens: populatedTokens, secret: fixture_ingestTokenSecret, now: fixture_tokensNow }),
  },
  async play({ canvasElement }) {
    const view = within(within(canvasElement).getByRole("dialog"));
    await userEvent.click(await view.findByRole("button", { name: "Revoke devbox" }));

    await expect(view.getByRole("button", { name: "Confirm revoke devbox" })).toBeVisible();
    await expect(view.queryByRole("button", { name: "Revoke devbox" })).toBeNull();
    await expect(view.getByRole("button", { name: "Revoke cloud-builder" })).toBeVisible();

    await userEvent.click(view.getByRole("button", { name: "Cancel revoking devbox" }));
    await expect(view.getByRole("button", { name: "Revoke devbox" })).toBeVisible();
    await expect(view.queryByRole("button", { name: "Confirm revoke devbox" })).toBeNull();
    await expect(view.getAllByText("Active")).toHaveLength(2);
  },
};

export const RevokeConfirmed: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({ tokens: populatedTokens, secret: fixture_ingestTokenSecret, now: fixture_tokensNow }),
  },
  async play({ canvasElement }) {
    const view = within(within(canvasElement).getByRole("dialog"));
    await userEvent.click(await view.findByRole("button", { name: "Revoke devbox" }));
    await userEvent.click(view.getByRole("button", { name: "Confirm revoke devbox" }));

    const devboxRow = view.getAllByTestId("TokensDialog--token")[0];
    await waitFor(() => expect(devboxRow).toHaveAttribute("data-revoked", "true"));
    await expect(within(devboxRow).getByTestId("TokensDialog--token-status")).toHaveTextContent("Revoked");
    await expect(within(devboxRow).getByTestId("TokensDialog--token-meta")).toHaveTextContent(
      "Created 3d ago · Last used 4m ago · Revoked just now",
    );
    await expect(within(devboxRow).queryByRole("button")).toBeNull();
  },
};

export const LoadError: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({
      tokens: populatedTokens,
      listErrors: ["HTTP 502: Bad Gateway"],
      secret: fixture_ingestTokenSecret,
      now: fixture_tokensNow,
    }),
  },
  async play({ canvasElement }) {
    const view = within(within(canvasElement).getByRole("dialog"));
    await expect(await view.findByRole("alert")).toHaveTextContent("HTTP 502: Bad Gateway");

    await userEvent.click(view.getByRole("button", { name: "Retry" }));
    await expect(await view.findAllByTestId("TokensDialog--token")).toHaveLength(3);
    await expect(view.queryByRole("alert")).toBeNull();
  },
};

export const LoadErrorPersists: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({
      listErrors: ["token store unavailable", "token store unavailable"],
      secret: fixture_ingestTokenSecret,
      now: fixture_tokensNow,
    }),
  },
  async play({ canvasElement }) {
    const view = within(within(canvasElement).getByRole("dialog"));
    await expect(await view.findByRole("alert")).toHaveTextContent("token store unavailable");

    await userEvent.click(view.getByRole("button", { name: "Retry" }));
    await expect(await view.findByRole("alert")).toHaveTextContent("token store unavailable");
    await expect(view.queryByTestId("TokensDialog--empty")).toBeNull();
    await expect(view.getByRole("button", { name: "Create token" })).toBeVisible();
  },
};

export const MutationErrors: Story = {
  args: {
    onClose: fn(),
    api: createMockTokensApi({
      tokens: [fixture_ingestTokenDevbox],
      createError: "label must be 1-64 characters",
      revokeError: "token not found",
      secret: fixture_ingestTokenSecret,
      now: fixture_tokensNow,
    }),
  },
  async play({ canvasElement }) {
    const view = within(within(canvasElement).getByRole("dialog"));
    await view.findByTestId("TokensDialog--list");

    await userEvent.type(view.getByLabelText("Machine label"), "devbox");
    await userEvent.click(view.getByRole("button", { name: "Create token" }));
    await expect(await view.findByTestId("TokensDialog--create-error")).toHaveTextContent(
      "label must be 1-64 characters",
    );
    await expect(view.queryByTestId("TokensDialog--secret")).toBeNull();
    await expect(view.getByLabelText("Machine label")).toHaveValue("devbox");
    await userEvent.type(view.getByLabelText("Machine label"), "2");
    await expect(view.queryByTestId("TokensDialog--create-error")).toBeNull();
    await userEvent.click(view.getByRole("button", { name: "Create token" }));
    await view.findByTestId("TokensDialog--create-error");

    await userEvent.click(view.getByRole("button", { name: "Revoke devbox" }));
    await userEvent.click(view.getByRole("button", { name: "Confirm revoke devbox" }));
    const revokeError = await view.findByTestId("TokensDialog--revoke-error");
    await expect(revokeError).toHaveTextContent("token not found");
    await expect(revokeError.closest('[data-testid="TokensDialog--token"]')).toHaveAttribute(
      "data-token-id",
      fixture_ingestTokenDevbox.id,
    );
    await expect(view.getByTestId("TokensDialog--token-status")).toHaveTextContent("Active");
    await expect(view.getByRole("button", { name: "Revoke devbox" })).toBeVisible();
  },
};
