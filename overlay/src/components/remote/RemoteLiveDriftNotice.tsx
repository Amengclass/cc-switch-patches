import { useTranslation } from "react-i18next";
import { AlertTriangle, Network } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { RemoteLiveStatus } from "@/lib/api/remote";

interface RemoteLiveDriftNoticeProps {
  status: RemoteLiveStatus | null;
  /** 有「当前卡」时才提供「重新应用」 */
  canReapply: boolean;
  busy?: boolean;
  onReapply: () => void;
  onImport: () => void;
}

/**
 * 远端配置漂移提示（不是卡片，不参与排序/拖拽/切换）。
 *
 * - live 与某张卡一致（managed）或没有配置（empty）：不渲染任何东西，
 *   「当前」只由卡片自己的高亮表达；
 * - live 被外部改过（unmanaged）：一行黄色提示 + 摘要 + 两个动作；
 * - 路由托管（route）：一行中性提示。
 */
export function RemoteLiveDriftNotice({
  status,
  canReapply,
  busy,
  onReapply,
  onImport,
}: RemoteLiveDriftNoticeProps) {
  const { t } = useTranslation();
  if (!status || status.state === "managed" || status.state === "empty") {
    return null;
  }

  if (status.state === "route") {
    return (
      <div
        role="status"
        className="mb-3 flex items-center gap-2 rounded-control border border-border bg-subtle px-3 py-2 text-caption text-fg-2"
      >
        <Network className="h-3.5 w-3.5 shrink-0" />
        <span className="min-w-0 truncate">
          {t("remote.live.route", {
            defaultValue: "远端已由 CC Switch 路由接管",
          })}
        </span>
      </div>
    );
  }

  const summary = [status.baseUrl, status.model].filter(Boolean).join(" · ");
  return (
    <div
      role="status"
      className="mb-3 flex flex-wrap items-center gap-2 rounded-control border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-caption text-fg-1"
    >
      <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-amber-500" />
      <span className="min-w-0">
        {t("remote.live.drift", {
          defaultValue: "远端配置已被外部修改，与列表不一致",
        })}
      </span>
      {summary && (
        <code className="min-w-0 truncate rounded-control bg-surface px-1.5 py-0.5 font-mono text-[11px] text-fg-2">
          {summary}
        </code>
      )}
      <span className="ms-auto flex shrink-0 items-center gap-1">
        {canReapply && (
          <Button
            variant="ghost"
            className="h-7 px-2 text-caption"
            disabled={busy}
            onClick={onReapply}
          >
            {t("remote.live.reapply", { defaultValue: "重新应用当前卡" })}
          </Button>
        )}
        <Button
          variant="outline"
          className="h-7 px-2 text-caption"
          disabled={busy || !status.liveConfig}
          onClick={onImport}
        >
          {busy
            ? t("remote.live.importing", { defaultValue: "导入中…" })
            : t("remote.live.import", { defaultValue: "导入为新卡片" })}
        </Button>
      </span>
    </div>
  );
}
