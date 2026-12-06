/**
 * 应用的可运行形态。
 *
 * 远端目标是 SSH 宿主机 / 容器（通常无图形界面）：桌面型应用在远端无法运行，
 * 改它的配置文件也没有任何东西会去读，所以远端场景下这些应用不可选。
 * 判据是「有没有能在无 GUI 环境里跑的运行时」，不是「有没有终端按钮」——
 * 例如 Agy 是桌面 IDE 的配套 CLI，有 `agy` 命令，因此可用。
 */

/** 只有桌面端、没有可在远端 headless 运行的应用。 */
const DESKTOP_ONLY_APPS: ReadonlySet<string> = new Set([
  "claude-desktop",
  "workbuddy",
  "zcode",
]);

export function isDesktopOnlyApp(app: string): boolean {
  return DESKTOP_ONLY_APPS.has(app);
}
