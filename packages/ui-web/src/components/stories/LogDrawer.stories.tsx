import type { Meta, StoryObj } from "@storybook/react";
import { fn, userEvent, expect, within } from "storybook/test";
import { LogDrawer } from "../LogDrawer";
import { fixture_agentStateRunning } from "./fixtures";

const meta: Meta<typeof LogDrawer> = {
  component: LogDrawer,
  title: "@agent-status/ui-web/components/LogDrawer",
};

export default meta;

type Story = StoryObj<typeof LogDrawer>;

const onClose = fn();

export const Default: Story = {
  args: {
    agent: fixture_agentStateRunning,
    onClose,
  },
  async play({ canvasElement }) {
    const canvas = within(canvasElement);
    const drawer = canvas.getByTestId("LogDrawer");
    await expect(drawer).toBeInTheDocument();
    await expect(canvas.getByTestId("LogDrawer--title")).toHaveTextContent("Build agent-status dashboard");

    // Exercise clicking debug button on drawer
    const debugBtn = canvas.getByTestId("LogDrawer--debug-button");
    await expect(debugBtn).toHaveAttribute("type", "button");
    await expect(debugBtn).toHaveAttribute("aria-label", "Copy debug command to clipboard");
    await userEvent.click(debugBtn);

    // Exercise clicking close button on drawer
    const closeBtn = canvas.getByTestId("LogDrawer--close-button");
    await expect(closeBtn).toHaveAttribute("type", "button");
    await expect(closeBtn).toHaveAttribute("aria-label", "Close log drawer");
    await userEvent.click(closeBtn);
    await expect(onClose).toHaveBeenCalledTimes(1);
  },
};

export const WithoutDebugCommand: Story = {
  args: {
    agent: { ...fixture_agentStateRunning, harness: "copilot" },
    onClose,
  },
  async play({ canvasElement }) {
    const canvas = within(canvasElement);
    await expect(canvas.getByTestId("LogDrawer--close-button")).toBeVisible();
    await expect(canvas.queryByTestId("LogDrawer--debug-button")).not.toBeInTheDocument();
  },
};
