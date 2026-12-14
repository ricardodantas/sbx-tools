// @ts-check
import { defineConfig } from "astro/config";
import tailwindcss from "@tailwindcss/vite";
import sitemap from "@astrojs/sitemap";

export default defineConfig({
  site: "https://sbxtools.dev", // no `base`: the site is at the domain root
  integrations: [
    // Only HTML pages: the 404 page and the Markdown and llms.txt alternates
    // (D-W15, D-W16) stay out.
    sitemap({ filter: (page) => !page.includes("/404") && !/\.(md|txt)$/.test(page) }),
  ],
  vite: { plugins: [tailwindcss()] },
});
