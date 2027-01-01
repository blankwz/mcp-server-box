export interface CustomRecipe {
  id: string;
  tag: string;
  title: string;
  desc: string;
  prompt: string;
}

export const RECIPE_SHARE_PREFIX = 'MCPBOX_RECIPE_V1:';
const STORAGE_KEY = 'mcpbox.custom_recipes.v1';

export function encodeRecipeShare(recipe: Pick<CustomRecipe, 'tag' | 'title' | 'desc' | 'prompt'>): string {
  const payload = {
    v: 1,
    tag: recipe.tag.trim() || '自定义',
    title: recipe.title.trim(),
    desc: recipe.desc.trim(),
    prompt: recipe.prompt.trim(),
  };
  return `${RECIPE_SHARE_PREFIX}${JSON.stringify(payload)}`;
}

export function decodeRecipeShare(raw: string): CustomRecipe[] {
  const trimmed = raw.trim();
  if (!trimmed) {
    throw new Error('请先粘贴玩法配方分享文本');
  }
  const jsonText = trimmed.startsWith(RECIPE_SHARE_PREFIX)
    ? trimmed.slice(RECIPE_SHARE_PREFIX.length).trim()
    : trimmed;

  let parsed: unknown;
  try {
    parsed = JSON.parse(jsonText);
  } catch {
    throw new Error('配方格式无效，请粘贴完整的 MCPBOX_RECIPE_V1 分享码或 JSON');
  }

  const list = Array.isArray(parsed) ? parsed : [parsed];
  const result: CustomRecipe[] = [];
  for (const item of list) {
    if (!item || typeof item !== 'object') continue;
    const obj = item as Record<string, unknown>;
    const title = typeof obj.title === 'string' ? obj.title.trim() : '';
    const prompt = typeof obj.prompt === 'string' ? obj.prompt.trim() : '';
    if (!title || !prompt) continue;
    const tag = typeof obj.tag === 'string' && obj.tag.trim() ? obj.tag.trim().slice(0, 16) : '导入配方';
    const desc =
      typeof obj.desc === 'string' && obj.desc.trim()
        ? obj.desc.trim().slice(0, 160)
        : '导入的自定义玩法指令，支持 {{workspace}} 自动替换项目名。';
    result.push({
      id: `custom_${Date.now()}_${Math.random().toString(36).slice(2, 7)}`,
      tag,
      title: title.slice(0, 48),
      desc,
      prompt: prompt.slice(0, 2000),
    });
  }

  if (result.length === 0) {
    throw new Error('未识别到有效配方（至少需要包含 title 和 prompt 字段）');
  }
  return result;
}

export function renderRecipePrompt(template: string, workspaceName: string): string {
  const ws = workspaceName.trim() || '我的项目';
  return template.replace(/\{\{\s*workspace\s*\}\}/gi, ws);
}

export function loadCustomRecipes(): CustomRecipe[] {
  if (typeof window === 'undefined') return [];
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (x): x is CustomRecipe =>
        Boolean(x) &&
        typeof x === 'object' &&
        typeof x.id === 'string' &&
        typeof x.title === 'string' &&
        typeof x.prompt === 'string'
    );
  } catch {
    return [];
  }
}

export function saveCustomRecipes(items: CustomRecipe[]): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(items.slice(0, 30)));
  } catch {
    // ignore storage quota errors
  }
}
