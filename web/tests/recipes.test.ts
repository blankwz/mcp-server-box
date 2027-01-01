import test from 'node:test';
import assert from 'node:assert/strict';
import {
  RECIPE_SHARE_PREFIX,
  decodeRecipeShare,
  encodeRecipeShare,
  renderRecipePrompt,
} from '../src/utils/recipeShare.ts';

test('encodeRecipeShare and decodeRecipeShare roundtrip single and array recipes', () => {
  const shareCode = encodeRecipeShare({
    tag: '效率',
    title: '周五自动整理下载目录',
    desc: '按文件类型分类并保留撤销快照',
    prompt: '帮我整理「{{workspace}}」里的所有文件',
  });
  assert.ok(shareCode.startsWith(RECIPE_SHARE_PREFIX));

  const decoded = decodeRecipeShare(shareCode);
  assert.equal(decoded.length, 1);
  assert.equal(decoded[0].title, '周五自动整理下载目录');
  assert.equal(decoded[0].tag, '效率');
  assert.equal(
    renderRecipePrompt(decoded[0].prompt, 'Downloads'),
    '帮我整理「Downloads」里的所有文件'
  );

  const batch = decodeRecipeShare(
    JSON.stringify([
      { title: '配方 A', prompt: '执行 A' },
      { title: '配方 B', prompt: '执行 B', tag: '自定义' },
    ])
  );
  assert.equal(batch.length, 2);
  assert.equal(batch[0].tag, '导入配方');
  assert.equal(batch[1].tag, '自定义');
});

test('decodeRecipeShare rejects malformed or empty input', () => {
  assert.throws(() => decodeRecipeShare(''), /请先粘贴/);
  assert.throws(() => decodeRecipeShare('not-json'), /配方格式无效/);
  assert.throws(() => decodeRecipeShare('{}'), /未识别到有效配方/);
});
