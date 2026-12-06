import React from 'react';
import type { UsageSummary } from '@/types/api';
import { formatPct, formatTokens, formatUsd } from '@/utils/format';

interface TokenCostChartProps {
  usage: UsageSummary | null;
}

export const TokenCostChart: React.FC<TokenCostChartProps> = ({ usage }) => {
  const roles = usage?.by_role ?? [];
  const maxTokens = Math.max(
    1,
    ...roles.map((r) => (r.input_tokens || 0) + (r.output_tokens || 0)),
  );

  return (
    <section
      data-testid="nf-usage-chart"
      aria-label="全局 Token 与 Prefix Cache 命中率看板"
      className="nf-card p-4 md:p-5"
    >
      <div className="flex flex-wrap items-baseline justify-between gap-2 mb-4">
        <div>
          <h2 className="text-base font-semibold text-[var(--nf-ink)]">
            Token 消耗与 Prefix-Cache 命中看板
          </h2>
          <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5">
            稳态前缀命中 KV Cache 可显著降低长篇续写成本与首字延迟
          </p>
        </div>
        <div className="flex items-center gap-4 text-xs text-[var(--nf-ink-secondary)]">
          <span className="inline-flex items-center gap-1.5">
            <span className="h-2.5 w-2.5 rounded-sm bg-[var(--nf-jade)] inline-block" />
            Cached Input
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span className="h-2.5 w-2.5 rounded-sm bg-[var(--nf-amber)] inline-block" />
            Uncached Input
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span className="h-2.5 w-2.5 rounded-sm bg-[var(--nf-accent)] inline-block" />
            Output
          </span>
        </div>
      </div>

      {/* KPI Strip */}
      <div className="grid grid-cols-2 md:grid-cols-4 gap-3 mb-5">
        <div className="rounded-lg bg-[var(--nf-surface-2)] p-3">
          <div className="text-xs text-[var(--nf-ink-muted)]">总输入 Tokens</div>
          <div className="nf-mono text-lg font-semibold mt-0.5 text-[var(--nf-ink)]">
            {formatTokens(usage?.total_input_tokens)}
          </div>
          <div className="text-[11px] text-[var(--nf-jade)] mt-0.5">
            缓存命中 {formatTokens(usage?.total_cached_tokens)}
          </div>
        </div>
        <div className="rounded-lg bg-[var(--nf-surface-2)] p-3">
          <div className="text-xs text-[var(--nf-ink-muted)]">Prefix Cache 命中率</div>
          <div className="nf-mono text-lg font-semibold mt-0.5 text-[var(--nf-jade)]">
            {formatPct(usage?.cache_hit_rate)}
          </div>
          <div className="text-[11px] text-[var(--nf-ink-muted)] mt-0.5">稳态前缀双锚定</div>
        </div>
        <div className="rounded-lg bg-[var(--nf-surface-2)] p-3">
          <div className="text-xs text-[var(--nf-ink-muted)]">总输出 Tokens</div>
          <div className="nf-mono text-lg font-semibold mt-0.5 text-[var(--nf-ink)]">
            {formatTokens(usage?.total_output_tokens)}
          </div>
          <div className="text-[11px] text-[var(--nf-ink-muted)] mt-0.5">
            最近 {usage?.recent_runs?.length ?? 0} 次调用
          </div>
        </div>
        <div className="rounded-lg bg-[var(--nf-surface-2)] p-3">
          <div className="text-xs text-[var(--nf-ink-muted)]">估算累计费用</div>
          <div className="nf-mono text-lg font-semibold mt-0.5 text-[var(--nf-accent)]">
            {formatUsd(usage?.total_cost_usd)}
          </div>
          <div className="text-[11px] text-[var(--nf-ink-muted)] mt-0.5">跨所有岗位与模型</div>
        </div>
      </div>

      {/* Stacked SVG Bar Chart by Role */}
      {roles.length === 0 ? (
        <div className="rounded-lg border border-dashed border-[var(--nf-border-strong)] p-5 text-center text-xs text-[var(--nf-ink-muted)]">
          暂无模型运行账单记录。启动起草、异模审校或拆书工序后，这里将实时统计各岗位 Token 与 Cache 命中率。
        </div>
      ) : (
        <div className="overflow-x-auto">
          <svg
            role="img"
            aria-label="按岗位分布的 Token 堆叠柱状图"
            viewBox={`0 0 640 ${Math.max(120, roles.length * 36 + 24)}`}
            className="w-full min-w-[420px] h-auto"
          >
            {roles.map((row, idx) => {
              const label = row.role || row.key || `role-${idx}`;
              const cached = Math.min(row.cached_tokens || 0, row.input_tokens || 0);
              const uncached = Math.max(0, (row.input_tokens || 0) - cached);
              const output = row.output_tokens || 0;
              const barMaxW = 360;
              const cachedW = (cached / maxTokens) * barMaxW;
              const uncachedW = (uncached / maxTokens) * barMaxW;
              const outputW = (output / maxTokens) * barMaxW;
              const y = idx * 36 + 12;

              return (
                <g key={label} transform={`translate(0, ${y})`}>
                  <text
                    x={0}
                    y={15}
                    className="fill-[var(--nf-ink-secondary)] text-[12px] font-medium"
                  >
                    {label}
                  </text>
                  <rect
                    x={120}
                    y={3}
                    width={barMaxW}
                    height={16}
                    rx={4}
                    className="fill-[var(--nf-surface-2)]"
                  />
                  {cachedW > 0 && (
                    <rect
                      x={120}
                      y={3}
                      width={Math.max(2, cachedW)}
                      height={16}
                      rx={3}
                      className="fill-[var(--nf-jade)]"
                    />
                  )}
                  {uncachedW > 0 && (
                    <rect
                      x={120 + cachedW}
                      y={3}
                      width={Math.max(2, uncachedW)}
                      height={16}
                      className="fill-[var(--nf-amber)]"
                    />
                  )}
                  {outputW > 0 && (
                    <rect
                      x={120 + cachedW + uncachedW}
                      y={3}
                      width={Math.max(2, outputW)}
                      height={16}
                      rx={3}
                      className="fill-[var(--nf-accent)]"
                    />
                  )}
                  <text
                    x={492}
                    y={15}
                    className="fill-[var(--nf-ink)] text-[11px] nf-mono"
                  >
                    {formatTokens((row.input_tokens || 0) + output)} · {formatUsd(row.cost_usd)}
                  </text>
                </g>
              );
            })}
          </svg>
        </div>
      )}
    </section>
  );
};
