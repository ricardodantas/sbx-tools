// Expressive Code themes for the docs (D-W23), built from the design
// system's colour tokens in docs-tokens.css, so code blocks use no colour the
// docs theme doesn't have. Expressive Code parses colours with tinycolor,
// which has no oklch(), so the tokens are converted to hex here.
import { readFileSync } from "node:fs";

const css = readFileSync(new URL("../styles/docs-tokens.css", import.meta.url), "utf8");

type Theme = "dark" | "light";

/** The body of the token block for a theme in docs-tokens.css. */
function block(theme: Theme): string {
  const selector = theme === "dark" ? /:root\s*\{/ : /:root\[data-theme="light"\]\s*\{/;
  const m = selector.exec(css);
  if (!m) throw new Error(`code-theme: no ${theme} token block in docs-tokens.css`);
  return css.slice(m.index + m[0].length, css.indexOf("}", m.index));
}

/** The value of `--<name>` for a theme in docs-tokens.css, as hex. */
export function token(theme: Theme, name: string): string {
  const value = new RegExp(`--${name}:\\s*([^;]+);`).exec(block(theme))?.[1].trim();
  if (!value) throw new Error(`code-theme: no --${name} in the ${theme} block of docs-tokens.css`);
  if (/^#[0-9a-f]{6}$/i.test(value)) return value.toLowerCase();
  const m = /^oklch\(([\d.]+)%\s+([\d.]+)\s+([\d.]+)\)$/.exec(value);
  if (!m) throw new Error(`code-theme: --${name} (${theme}) is neither oklch() nor #rrggbb: ${value}`);
  return oklchToHex(Number(m[1]) / 100, Number(m[2]), Number(m[3]));
}

/** OKLCH to sRGB hex (Björn Ottosson's OKLab matrices), clamped to the gamut. */
function oklchToHex(l: number, c: number, h: number): string {
  const a = c * Math.cos((h * Math.PI) / 180);
  const b = c * Math.sin((h * Math.PI) / 180);
  const l_ = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m_ = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s_ = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const linear = [
    4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
    -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
    -0.0041960863 * l_ - 0.7034186147 * m_ + 1.707614701 * s_,
  ];
  return `#${linear
    .map((v) => {
      const srgb = v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055;
      return Math.round(Math.min(1, Math.max(0, srgb)) * 255)
        .toString(16)
        .padStart(2, "0");
    })
    .join("")}`;
}

interface Palette {
  bg: string;
  fg: string;
  comment: string;
  string: string;
  keyword: string;
  variable: string;
}

/** A VS Code theme: few scopes, so code reads like the landing page's blocks. */
function theme(name: string, type: "dark" | "light", p: Palette) {
  return {
    name,
    type,
    colors: { "editor.background": p.bg, "editor.foreground": p.fg },
    tokenColors: [
      { scope: ["comment", "punctuation.definition.comment"], settings: { foreground: p.comment, fontStyle: "" } },
      { scope: ["string", "string.quoted", "markup.inline.raw"], settings: { foreground: p.string } },
      {
        scope: ["keyword", "storage", "entity.name.function", "support.function", "entity.name.tag", "support.type.property-name"],
        settings: { foreground: p.keyword },
      },
      { scope: ["variable", "constant", "entity.other.attribute-name", "punctuation"], settings: { foreground: p.variable } },
    ],
  };
}

// The design system's code colours: comments muted, keys ink-2, strings
// accent, everything else ink, on paper-2.
const palette = (t: Theme): Palette => ({
  bg: token(t, "paper-2"),
  fg: token(t, "ink"),
  comment: token(t, "muted"),
  string: token(t, "accent"),
  keyword: token(t, "ink-2"),
  variable: token(t, "ink"),
});

export const codeThemes = [theme("sbx-dark", "dark", palette("dark")), theme("sbx-light", "light", palette("light"))];
