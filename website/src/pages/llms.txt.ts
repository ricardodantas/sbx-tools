// /llms.txt (D-W16), built from the same data as the pages.
import type { APIRoute } from "astro";
import { llmsTxt, textHeaders } from "../lib/markdown";

export const GET: APIRoute = () => new Response(llmsTxt(), { headers: textHeaders });
