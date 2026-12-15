// @ts-check
import { defineConfig } from "astro/config";
import tailwindcss from "@tailwindcss/vite";
import sitemap from "@astrojs/sitemap";
import starlight from "@astrojs/starlight";
import { docsNav } from "./src/data/docs-nav.ts";
import { codeThemes } from "./src/lib/code-theme.ts";
import { copyCommandsOnly } from "./src/lib/code-copy.ts";

const REPO_URL = "https://github.com/ricardodantas/sbx-tools";

// The design system's CodeBlock frames: no window dots, title bars and
// tabs from the tokens. Applied in customizeTheme because Starlight's
// useStarlightUiThemeColors writes its own frame colours into each theme,
// which beat the global styleOverrides.
const codeFrames = {
  shadowColor: "transparent",
  frameBoxShadowCssValue: "none",
  terminalTitlebarDotsOpacity: "0",
  terminalTitlebarBackground: "var(--paper-3)",
  terminalTitlebarForeground: "var(--muted)",
  terminalTitlebarBorderBottomColor: "var(--rule)",
  terminalBackground: "var(--paper-2)",
  editorBackground: "var(--paper-2)",
  editorTabBarBackground: "var(--paper-3)",
  editorActiveTabBackground: "var(--paper-2)",
  editorActiveTabIndicatorTopColor: "transparent",
  editorActiveTabIndicatorBottomColor: "var(--accent)",
};

export default defineConfig({
  site: "https://sbxtools.dev", // no `base`: the site is at the domain root
  // Starlight turns on link prefetch when this is unset, and Astro then adds
  // its script to every page, the landing page too (D-W26).
  prefetch: false,
  // The 1Password guide became the secrets guide in CLI 1.21.0; old links
  // land there (a meta-refresh page on this static build).
  redirects: { "/docs/guides/1password": "/docs/guides/secrets/" },
  integrations: [
    // The docs under /docs/ (D-W18 to D-W24). Starlight comes before sitemap
    // so the sitemap below, with its filter, stays the only one.
    starlight({
      title: "sbx-tools docs",
      description: "Run coding agents in Docker Sandboxes with your own setup: install, guides and reference for sbx-tools.",
      disable404Route: true, // keep src/pages/404.astro
      social: [{ icon: "github", label: "GitHub", href: REPO_URL }],
      editLink: { baseUrl: `${REPO_URL}/edit/main/website/src/content/docs/` },
      sidebar: docsNav.map((group) => ({ label: group.label, items: [...group.slugs] })),
      customCss: [
        "@fontsource-variable/martian-mono/wdth.css",
        "./src/styles/docs-tokens.css",
        "./src/styles/docs.css",
      ],
      components: {
        Head: "./src/components/docs/Head.astro",
        SiteTitle: "./src/components/docs/SiteTitle.astro",
        PageTitle: "./src/components/docs/PageTitle.astro",
        Footer: "./src/components/docs/Footer.astro",
      },
      expressiveCode: {
        themes: codeThemes,
        useStarlightUiThemeColors: true,
        plugins: [copyCommandsOnly],
        customizeTheme: (theme) => {
          theme.styleOverrides.frames = { ...theme.styleOverrides.frames, ...codeFrames };
          return theme;
        },
        styleOverrides: {
          // The design system's CodeBlock: square, no shadow, no window dots.
          borderRadius: "0",
          borderColor: "var(--rule)",
          codeBackground: "var(--paper-2)",
          codeFontFamily: "var(--sl-font-mono)",
          uiFontFamily: "var(--sl-font)",
          codeFontSize: "var(--sl-text-code)",
          codeLineHeight: "1.7",
        },
      },
    }),
    // Only HTML pages: the 404 page and the Markdown and llms.txt alternates
    // (D-W15, D-W16) stay out.
    sitemap({ filter: (page) => !page.includes("/404") && !/\.(md|txt)$/.test(page) }),
  ],
  vite: { plugins: [tailwindcss()] },
});
