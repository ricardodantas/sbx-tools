// /llms-full.txt (D-W16, D-W24): every page's Markdown twin in one file,
// the landing page first, then the docs in sidebar order.
import type { APIRoute } from "astro";
import { llmsFullTxt, textHeaders } from "../lib/markdown";
import { getDocsMarkdown } from "../lib/docs";

export const GET: APIRoute = async () => new Response(llmsFullTxt(await getDocsMarkdown()), { headers: textHeaders });
