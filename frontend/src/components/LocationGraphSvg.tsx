import React from 'react';
import type { LocationNode, TravelEdge } from '@/types/api';

interface LocationGraphSvgProps {
  nodes: LocationNode[];
  edges: TravelEdge[];
  presentByLocation?: Record<string, string[]>;
  onSelectLocation?: (locationId: string) => void;
  selectedLocationId?: string;
}

export const LocationGraphSvg: React.FC<LocationGraphSvgProps> = ({
  nodes,
  edges,
  presentByLocation = {},
  onSelectLocation,
  selectedLocationId,
}) => {
  const width = 680;
  const height = 300;
  const cx = width / 2;
  const cy = height / 2;
  const rx = 230;
  const ry = 105;

  const coords = new Map<string, { x: number; y: number }>();
  nodes.forEach((n, idx) => {
    if (typeof n.x === 'number' && typeof n.y === 'number') {
      coords.set(n.id, { x: n.x, y: n.y });
    } else {
      const angle = (idx / Math.max(1, nodes.length)) * Math.PI * 2 - Math.PI / 2;
      coords.set(n.id, {
        x: cx + Math.cos(angle) * rx,
        y: cy + Math.sin(angle) * ry,
      });
    }
  });

  if (nodes.length === 0) {
    return (
      <div className="rounded-lg border border-dashed border-[var(--nf-border-strong)] p-6 text-center text-xs text-[var(--nf-ink-muted)]">
        尚未在 locations.toml 中定义空间节点。添加地点与通行边后，CFL 时空可达性校验器将自动防止人物瞬移穿帮。
      </div>
    );
  }

  return (
    <div className="w-full overflow-x-auto rounded-lg border border-[var(--nf-border)] bg-[var(--nf-surface)] p-2">
      <svg
        role="img"
        aria-label="世界地点空间拓扑与最小通行耗时图"
        viewBox={`0 0 ${width} ${height}`}
        className="w-full min-w-[460px] h-auto"
      >
        {edges.map((edge, i) => {
          const a = coords.get(edge.from);
          const b = coords.get(edge.to);
          if (!a || !b) return null;
          const mx = (a.x + b.x) / 2;
          const my = (a.y + b.y) / 2;
          return (
            <g key={`${edge.from}-${edge.to}-${edge.mode}-${i}`}>
              <line
                x1={a.x}
                y1={a.y}
                x2={b.x}
                y2={b.y}
                stroke="var(--nf-border-strong)"
                strokeWidth={1.8}
              />
              <rect
                x={mx - 34}
                y={my - 9}
                width={68}
                height={18}
                rx={4}
                fill="var(--nf-surface-2)"
                stroke="var(--nf-border)"
              />
              <text
                x={mx}
                y={my + 3}
                textAnchor="middle"
                className="fill-[var(--nf-ink-secondary)] text-[10px] nf-mono"
              >
                {edge.mode}{' '}
                {edge.min_hours >= 24
                  ? `${(edge.min_hours / 24).toFixed(1)}d`
                  : `${edge.min_hours}h`}
              </text>
            </g>
          );
        })}

        {nodes.map((node) => {
          const pos = coords.get(node.id);
          if (!pos) return null;
          const present = presentByLocation[node.id] ?? [];
          const selected = selectedLocationId === node.id;
          return (
            <g
              key={node.id}
              className="cursor-pointer"
              onClick={() => onSelectLocation?.(node.id)}
            >
              <circle
                cx={pos.x}
                cy={pos.y}
                r={selected ? 22 : 18}
                fill={selected ? 'var(--nf-accent)' : 'var(--nf-surface-2)'}
                stroke={selected ? 'var(--nf-accent)' : 'var(--nf-ink-secondary)'}
                strokeWidth={2}
              />
              <text
                x={pos.x}
                y={pos.y + 4}
                textAnchor="middle"
                className={`text-[11px] font-semibold ${
                  selected ? 'fill-white' : 'fill-[var(--nf-ink)]'
                }`}
              >
                {node.name.slice(0, 4)}
              </text>
              {present.length > 0 && (
                <text
                  x={pos.x}
                  y={pos.y + 32}
                  textAnchor="middle"
                  className="fill-[var(--nf-jade)] text-[10px] font-medium"
                >
                  {present.length}人在场
                </text>
              )}
            </g>
          );
        })}
      </svg>
    </div>
  );
};
