// The home page as Markdown, at /index.md (D-W15). A static file endpoint:
// Astro calls GET once at build time and writes the body to dist/index.md.
import type { APIRoute } from "astro";
import { homeMarkdown, markdownHeaders } from "../lib/markdown";

export const GET: APIRoute = () => new Response(homeMarkdown(), { headers: markdownHeaders });
