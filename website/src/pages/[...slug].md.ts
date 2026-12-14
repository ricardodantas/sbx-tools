// Each docs page as Markdown at its path plus ".md" (D-W24): /docs/ is
// /docs.md, /docs/install/ is /docs/install.md. A static file endpoint, like
// index.md.ts.
import type { APIRoute, GetStaticPaths, InferGetStaticPropsType } from "astro";
import { getDocs, docsMarkdown } from "../lib/docs";
import { markdownHeaders } from "../lib/markdown";

export const getStaticPaths = (async () =>
  (await getDocs()).map((entry) => ({ params: { slug: entry.id }, props: { entry } }))) satisfies GetStaticPaths;

type Props = InferGetStaticPropsType<typeof getStaticPaths>;

export const GET: APIRoute<Props> = ({ props }) => new Response(docsMarkdown(props.entry), { headers: markdownHeaders });
