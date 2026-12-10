import { test, expect } from "@playwright/test";
import { randomBytes } from "node:crypto";
import { request } from "node:http";
import { createTestStack, type ITestStack } from "./helpers/testStack";
import type { IWindowWithAgentStatus } from "../src/types";

function ingestUpgradeStatus(port: number, token: string): Promise<number> {
  return new Promise((resolveStatus, reject) => {
    const upgrade = request({
      host: "127.0.0.1",
      port,
      path: "/ws/ingest",
      headers: {
        Authorization: `Bearer ${token}`,
        Connection: "Upgrade",
        Upgrade: "websocket",
        "Sec-WebSocket-Version": "13",
        "Sec-WebSocket-Key": randomBytes(16).toString("base64"),
      },
    });
    upgrade.once("upgrade", (response, socket) => {
      socket.destroy();
      resolveStatus(response.statusCode ?? 0);
    });
    upgrade.once("response", (response) => {
      response.resume();
      resolveStatus(response.statusCode ?? 0);
    });
    upgrade.once("error", reject);
    upgrade.end();
  });
}

test.describe.serial("Ingest token management E2E", () => {
  let stack: ITestStack;

  test.beforeAll(async () => {
    stack = await createTestStack("ingest-tokens");
    await stack.start();
  });

  test.afterAll(async () => {
    if (stack) {
      await stack.stop();
    }
  });

  test("creates a machine token that authenticates ingest and revokes it from the dashboard", async ({ page }) => {
    await page.addInitScript((apiUrl) => {
      (window as unknown as IWindowWithAgentStatus).__AGENT_STATUS_API_URL__ = apiUrl;
    }, `http://localhost:${stack.serverPort}`);
    await page.goto("/");

    await page.getByTestId("Header--tokens-button").click();
    await expect(page.getByTestId("TokensDialog--empty")).toBeVisible();

    await page.getByTestId("TokensDialog--label-input").fill("e2e-box");
    await page.getByTestId("TokensDialog--create-button").click();

    const secretField = page.getByTestId("TokensDialog--secret-value");
    await expect(secretField).toHaveValue(/^ast_[A-Za-z0-9_-]{43}$/);
    const secret = await secretField.inputValue();

    expect(await ingestUpgradeStatus(stack.ingesterPort, secret)).toBe(101);

    await page.getByTestId("TokensDialog--done-button").click();
    await expect(page.getByTestId("TokensDialog--secret")).toHaveCount(0);

    const row = page.getByTestId("TokensDialog--token").filter({ hasText: "e2e-box" });
    await expect(row).toContainText("Active");
    await row.getByTestId("TokensDialog--revoke-button").click();
    await row.getByTestId("TokensDialog--confirm-revoke-button").click();
    await expect(row).toContainText("Revoked");

    expect(await ingestUpgradeStatus(stack.ingesterPort, secret)).toBe(401);
  });
});
