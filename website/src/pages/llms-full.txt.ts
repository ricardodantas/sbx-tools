// /llms-full.txt (D-W16): every page's Markdown twin in one file.
import type { APIRoute } from "astro";
import { llmsFullTxt, textHeaders } from "../lib/markdown";

export const GET: APIRoute = () => new Response(llmsFullTxt(), { headers: textHeaders });
