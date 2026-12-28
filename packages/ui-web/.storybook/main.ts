import { mergeRsbuildConfig } from "@rsbuild/core";
import { pluginReact } from "@rsbuild/plugin-react";
import tailwindcss from "@tailwindcss/postcss";
import type { StorybookConfig } from "storybook-react-rsbuild";

const interactionTests = process.env.AGENT_STATUS_STORYBOOK_TEST === "1";

const config: StorybookConfig = {
  stories: ["../src/**/*.stories.tsx"],
  // The Playwright previews share one server but don't need the docs synchronization service.
  features: interactionTests ? { docgenServer: false } : undefined,
  typescript: interactionTests ? { reactDocgen: false } : undefined,
  framework: {
    name: "storybook-react-rsbuild",
    options: interactionTests ? { builder: { lazyCompilation: false } } : {},
  },
  rsbuildFinal(rsbuildConfig) {
    return mergeRsbuildConfig(rsbuildConfig, {
      plugins: [pluginReact()],
      tools: {
        postcss: {
          postcssOptions: {
            plugins: [tailwindcss()],
          },
        },
      },
    });
  },
};

export default config;
