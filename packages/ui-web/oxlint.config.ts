import createOxlintConfig from "@alexgorbatchev/typescript-ai-policy/oxlint-config";

export default createOxlintConfig({
  ignorePatterns: [
    "dist/**",
    "src/main.tsx",
    // Installed and written by the glossary tool
    "glossary/changes.mjs",
    "glossary/media.mjs",
    "glossary/record.mjs",
    "glossary/refresh.mjs",
    "glossary/site/glossary.css",
    "glossary/site/glossary.js",
    "glossary/site/index.html",
    "glossary/site/labels.js",
    "glossary/site/previews.js",
    "glossary/site/search.js",
    "glossary/site/theme.js",
    "glossary/site/viewer.js",
    "glossary/sources.mjs",
    "glossary/tool.json",
    "glossary/seen.json",
    "glossary/site/screens.js",
    "glossary/changes/**",
  ],
});
