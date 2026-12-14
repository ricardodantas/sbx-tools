// /llms.txt (D-W16, D-W24), built from the same data as the pages.
import type { APIRoute } from "astro";
import { llmsTxt, textHeaders } from "../lib/markdown";
import { getDocsMarkdown } from "../lib/docs";

export const GET: APIRoute = async () => new Response(llmsTxt(await getDocsMarkdown()), { headers: textHeaders });
