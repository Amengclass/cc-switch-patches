#!/usr/bin/env node
// normalize-eol.mjs — 把源码树里的文本文件统一成 LF
//
// 为什么需要：我们的工作树在 Windows 上被 git/工具写成 CRLF，而官方 tarball 是 LF。
// repack 用 git diff 逐字节比较，CRLF 差异会让「没改过的文件」也整份进补丁
// （diff 显示整个文件替换），补丁会变成噪声且体积暴涨。
//
// 用法: node normalize-eol.mjs <源码树目录> [--check]
//   --check  只报告有多少文件需要转换，不写盘
import fs from "node:fs";
import path from "node:path";

const [, , root, mode] = process.argv;
if (!root) {
  console.error("用法: node normalize-eol.mjs <源码树目录> [--check]");
  process.exit(2);
}
const checkOnly = mode === "--check";

const SKIP_DIRS = new Set([
  ".git", "node_modules", "target", "dist", ".vite", ".claude",
  "tmp-official", "gen", ".reasonix", "src-tauri/target",
]);
const BINARY_EXT = new Set([
  ".png", ".jpg", ".jpeg", ".gif", ".webp", ".ico", ".icns", ".bmp",
  ".zip", ".gz", ".tgz", ".tar", ".7z", ".rar",
  ".woff", ".woff2", ".ttf", ".otf", ".eot",
  ".exe", ".dll", ".so", ".dylib", ".node", ".wasm",
  ".pdf", ".mp3", ".mp4", ".webm",
  ".db", ".sqlite", ".sqlite3",
]);

let scanned = 0;
let converted = 0;
const samples = [];

function walk(dir) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (SKIP_DIRS.has(entry.name)) continue;
      walk(full);
      continue;
    }
    if (!entry.isFile()) continue;
    if (BINARY_EXT.has(path.extname(entry.name).toLowerCase())) continue;
    scanned++;
    const buf = fs.readFileSync(full);
    // 二进制探测：前 8KB 有 NUL 就跳过
    const probe = buf.subarray(0, 8192);
    if (probe.includes(0)) continue;
    if (!buf.includes(0x0d)) continue;
    const text = buf.toString("utf8");
    if (!text.includes("\r\n")) continue;
    if (!checkOnly) fs.writeFileSync(full, text.replace(/\r\n/g, "\n"), "utf8");
    converted++;
    if (samples.length < 8) samples.push(path.relative(root, full));
  }
}

walk(root);
console.log(`  EOL: 扫描 ${scanned} 个文本文件，${checkOnly ? "需转换" : "已转换"} ${converted} 个 CRLF→LF`);
for (const s of samples) console.log(`    - ${s}`);
