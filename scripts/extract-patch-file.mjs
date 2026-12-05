#!/usr/bin/env node
// extract-patch-file.mjs — 从一份多文件 patch 里抽出「单个文件」的 diff 段
//
// 用法: node extract-patch-file.mjs <patch 文件> <仓库相对路径> <输出文件>
// 退出码: 0 抽到并写入；1 没找到该文件
import fs from "node:fs";

const [, , patchPath, target, outPath] = process.argv;
if (!patchPath || !target || !outPath) {
  console.error("用法: node extract-patch-file.mjs <patch> <path> <out>");
  process.exit(2);
}
const text = fs.readFileSync(patchPath, "utf8");
const lines = text.split("\n");
const wanted = `b/${target.replace(/\\/g, "/")}`;

let start = -1;
for (let i = 0; i < lines.length; i++) {
  const line = lines[i];
  if (!line.startsWith("diff --git ")) continue;
  // diff --git a/x b/x
  const match = line.match(/^diff --git a\/(.+?) b\/(.+)$/);
  if (!match) continue;
  if (start >= 0) {
    // 上一段结束
    break;
  }
  if (match[2] === target.replace(/\\/g, "/")) {
    start = i;
  }
}
if (start < 0) {
  console.error(`patch 里没有 ${wanted}`);
  process.exit(1);
}
let end = lines.length;
for (let i = start + 1; i < lines.length; i++) {
  if (lines[i].startsWith("diff --git ")) {
    end = i;
    break;
  }
}
fs.writeFileSync(outPath, lines.slice(start, end).join("\n") + "\n", "utf8");
console.log(`extracted ${target} (${end - start} lines)`);
