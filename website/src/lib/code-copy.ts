// An Expressive Code plugin (D-W23). The copy button of a `console` block
// copies the commands only, without the `$ ` prompt, comment lines or
// output, so a pasted block runs as is. And every code block gets a name:
// Expressive Code makes a block that scrolls a `region` landmark, and
// unnamed landmarks can't be told apart (axe landmark-unique).
import { definePlugin } from "@astrojs/starlight/expressive-code";

/** The parts of a hast node the walk reads. */
interface HastNode {
  properties?: Record<string, unknown>;
  children?: readonly unknown[];
}

// Expressive Code joins the lines of data-code with U+007F.
const LINE_SEPARATOR = "\u007f";
const SESSION_LANGUAGES = new Set(["console", "shellsession"]);

/** `$ a \`, `  --b`, `output`, `$ c` → `a \`, `  --b`, `c`. */
export function commandsOnly(session: string): string {
  const kept: string[] = [];
  let continuing = false;
  for (const line of session.split(LINE_SEPARATOR)) {
    if (line.startsWith("$ ")) kept.push(line.slice(2));
    else if (continuing) kept.push(line);
    else continue;
    continuing = line.trimEnd().endsWith("\\");
  }
  return kept.join(LINE_SEPARATOR);
}

const SHELL_LANGUAGES = new Set([...SESSION_LANGUAGES, "sh", "bash", "zsh", "shell"]);

/**
 * "console code: sbx run omp / sbx ls". For shell, the first three commands,
 * each with its `\` continuation lines (a console block's output lines are
 * skipped); for anything else, the first three lines that aren't comments.
 * Enough that two blocks on a page that start alike differ; scripts/
 * check-dist.mjs fails on two that don't.
 */
export function blockName(language: string, code: string): string {
  const lines = code.split("\n").filter((l) => l.trim() && !l.trimStart().startsWith("#"));
  let text: string;
  if (SHELL_LANGUAGES.has(language)) {
    const session = SESSION_LANGUAGES.has(language);
    const commands: string[] = [];
    let current: string[] | undefined;
    for (const line of lines) {
      if (!current && session && !line.startsWith("$ ")) continue;
      current ??= [];
      // Drop the prompt, a trailing `\` and an aligned "   # comment".
      current.push(line.replace(/^\$ /, "").replace(/\s{2,}#.*$/, "").replace(/\\\s*$/, "").trim());
      if (line.trimEnd().endsWith("\\")) continue;
      commands.push(current.join(" "));
      current = undefined;
      if (commands.length === 3) break;
    }
    if (current) commands.push(current.join(" "));
    text = commands.join(" / ");
  } else {
    text = lines.slice(0, 3).map((l) => l.trim()).join(" / ");
  }
  return `${language || "text"} code: ${text}`;
}

function walk(node: HastNode, visit: (n: HastNode) => void): void {
  visit(node);
  for (const child of node.children ?? []) if (typeof child === "object" && child !== null) walk(child, visit);
}

export const copyCommandsOnly = definePlugin({
  name: "sbx-copy-commands-only",
  hooks: {
    postprocessRenderedBlock({ codeBlock, renderData }) {
      walk(renderData.blockAst, (n) => {
        if ((n as { tagName?: string }).tagName === "pre" && n.properties) {
          n.properties["aria-label"] = blockName(codeBlock.language, codeBlock.code);
        }
      });
    },
    // The group hook runs after every block hook, so the copy button exists.
    postprocessRenderedBlockGroup({ renderData, renderedGroupContents }) {
      if (!renderedGroupContents.some(({ codeBlock }) => SESSION_LANGUAGES.has(codeBlock.language))) return;
      walk(renderData.groupAst, (n) => {
        for (const key of ["dataCode", "data-code"]) {
          const code = n.properties?.[key];
          if (typeof code === "string" && n.properties) n.properties[key] = commandsOnly(code);
        }
      });
    },
  },
});
