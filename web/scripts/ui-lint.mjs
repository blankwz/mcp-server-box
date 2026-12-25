import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const WEB_ROOT = path.resolve(__dirname, '..');
const SRC_DIR = path.join(WEB_ROOT, 'src');
const BASELINE_PATH = path.join(__dirname, 'ui-lint-baseline.json');

const HEX_RE = /['"`:\s,(]#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{4}|[0-9a-fA-F]{3})(?![0-9a-fA-F\w])/g;
const FONT_SIZE_NUM_RE = /\bfontSize\s*:\s*\d+/g;
const INLINE_STYLE_RE = /\bstyle=\{\{/g;
const ANT_OVERRIDE_RE = /\.ant-[a-zA-Z0-9_-]+/g;

function walkFiles(dir, extFilter, out = []) {
  const entries = fs.readdirSync(dir, { withFileTypes: true });
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walkFiles(full, extFilter, out);
    } else if (entry.isFile() && extFilter(full)) {
      out.push(full);
    }
  }
  return out;
}

const tsxFiles = walkFiles(SRC_DIR, (f) => f.endsWith('.tsx'));
const cssFiles = walkFiles(SRC_DIR, (f) => f.endsWith('.css'));

let totalHex = 0;
let totalFontSize = 0;
let totalInlineStyle = 0;
const perFile = [];

for (const file of tsxFiles) {
  const rel = path.relative(WEB_ROOT, file).replace(/\\/g, '/');
  if (rel.startsWith('src/theme/tokens')) continue;
  const content = fs.readFileSync(file, 'utf8');
  const hex = (content.match(HEX_RE) || []).length;
  const fontSize = (content.match(FONT_SIZE_NUM_RE) || []).length;
  const inlineStyle = (content.match(INLINE_STYLE_RE) || []).length;
  totalHex += hex;
  totalFontSize += fontSize;
  totalInlineStyle += inlineStyle;
  if (hex > 0 || fontSize > 0 || inlineStyle > 0) {
    perFile.push({ file: rel, hex, fontSize, inlineStyle });
  }
}

let cssHex = 0;
let antOverrides = 0;
const tokensV3Src = fs.readFileSync(path.join(SRC_DIR, 'theme', 'tokens.v3.ts'), 'utf8');
const definedMbVars = new Set(
  (tokensV3Src.match(/--mb-[a-z0-9-]+/g) || []).concat(['--mb-font-sans', '--mb-font-mono'])
);
const undefinedMbVarRefs = [];
const MB_VAR_USE_RE = /var\(\s*(--mb-[a-z0-9-]+)\s*(?:,|\))/g;

for (const file of cssFiles) {
  const rel = path.relative(WEB_ROOT, file).replace(/\\/g, '/');
  const content = fs.readFileSync(file, 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
  cssHex += (content.match(HEX_RE) || []).length;
  for (const m of content.matchAll(MB_VAR_USE_RE)) {
    const varName = m[1];
    if (!definedMbVars.has(varName)) {
      undefinedMbVarRefs.push(`${rel}: ${varName}`);
    }
  }
  if (rel.startsWith('src/theme/')) {
    const ruleHeaders = content.split('}').map((chunk) => chunk.split('{')[0] || '');
    for (const header of ruleHeaders) {
      if (ANT_OVERRIDE_RE.test(header)) {
        antOverrides += 1;
      }
      ANT_OVERRIDE_RE.lastIndex = 0;
    }
  }
}

if (undefinedMbVarRefs.length > 0) {
  console.error(
    `[ui-lint] FAIL: Found undefined --mb-* CSS variable reference(s):\n  - ${undefinedMbVarRefs.join('\n  - ')}`
  );
  process.exit(1);
}

const current = {
  hex: totalHex,
  numericFontSize: totalFontSize,
  inlineStyle: totalInlineStyle,
  cssHex,
  themeAntOverrides: antOverrides,
};

const args = new Set(process.argv.slice(2));
const isUpdate = args.has('--update');
const isInit = args.has('--init');
const isVerbose = args.has('--verbose');

console.log('[ui-lint] Current metrics:', JSON.stringify(current));

if (isVerbose) {
  const top = [...perFile]
    .sort((a, b) => b.hex * 10 + b.fontSize * 5 + b.inlineStyle - (a.hex * 10 + a.fontSize * 5 + a.inlineStyle))
    .slice(0, 15);
  console.table(top);
}

if (current.cssHex > 0) {
  console.error(`[ui-lint] FAIL: Found ${current.cssHex} raw hex color(s) inside src/**/*.css (must be 0).`);
  process.exit(1);
}

if (current.themeAntOverrides > 10) {
  console.error(
    `[ui-lint] FAIL: Found ${current.themeAntOverrides} .ant-* rule(s) in src/theme/*.css (must be <= 10).`
  );
  process.exit(1);
}

if (!fs.existsSync(BASELINE_PATH)) {
  if (isUpdate || isInit) {
    fs.writeFileSync(BASELINE_PATH, `${JSON.stringify(current, null, 2)}\n`, 'utf8');
    console.log(`[ui-lint] Created baseline at ${path.relative(WEB_ROOT, BASELINE_PATH)}`);
    process.exit(0);
  }
  console.error('[ui-lint] Baseline file missing. Run with --init to create initial baseline.');
  process.exit(1);
}

const baseline = JSON.parse(fs.readFileSync(BASELINE_PATH, 'utf8'));
const regressions = [];
for (const key of ['hex', 'numericFontSize', 'inlineStyle']) {
  if (current[key] > baseline[key]) {
    regressions.push(`${key}: ${current[key]} > baseline ${baseline[key]}`);
  }
}

if (regressions.length > 0 && !isInit) {
  console.error(`[ui-lint] FAIL — UI lint metrics regressed:\n  - ${regressions.join('\n  - ')}`);
  process.exit(1);
}

if (isUpdate || isInit) {
  fs.writeFileSync(BASELINE_PATH, `${JSON.stringify(current, null, 2)}\n`, 'utf8');
  console.log('[ui-lint] Updated baseline:', JSON.stringify(current));
} else {
  console.log('[ui-lint] PASS against baseline:', JSON.stringify(baseline));
}
