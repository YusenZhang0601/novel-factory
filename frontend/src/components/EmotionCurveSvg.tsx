import React from 'react';
import type { ShortBeat } from '@/types/api';

interface EmotionCurveSvgProps {
  beats: ShortBeat[];
  selectedIndex?: number;
  onSelectBeat?: (index: number) => void;
}

export const EmotionCurveSvg: React.FC<EmotionCurveSvgProps> = ({
  beats,
  selectedIndex,
  onSelectBeat,
}) => {
  const width = 680;
  const height = 220;
  const padX = 44;
  const padY = 24;
  const plotW = width - padX * 2;
  const plotH = height - padY * 2;

  const yForScore = (score: number) => {
    const clamped = Math.max(-9, Math.min(9, score));
    return padY + ((9 - clamped) / 18) * plotH;
  };

  const points = beats.map((b, i) => {
    const x = beats.length <= 1 ? padX + plotW / 2 : padX + (i / (beats.length - 1)) * plotW;
    const y = yForScore(b.emotion_score);
    return { x, y, beat: b, i };
  });

  const polyline = points.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' ');
  const zeroY = yForScore(0);

  return (
    <div className="w-full overflow-x-auto rounded-lg border border-[var(--nf-border)] bg-[var(--nf-surface)] p-3">
      <svg
        role="img"
        aria-label="短篇 8 至 12 节情绪过山车曲线 (-9 到 +9)"
        viewBox={`0 0 ${width} ${height}`}
        className="w-full min-w-[480px] h-auto"
      >
        {/* Grid lines */}
        {[-9, -5, 0, 5, 9].map((tick) => {
          const y = yForScore(tick);
          return (
            <g key={tick}>
              <line
                x1={padX}
                x2={width - padX}
                y1={y}
                y2={y}
                stroke="var(--nf-border)"
                strokeDasharray={tick === 0 ? undefined : '4 4'}
                strokeWidth={tick === 0 ? 1.5 : 1}
              />
              <text
                x={padX - 8}
                y={y + 4}
                textAnchor="end"
                className="fill-[var(--nf-ink-muted)] text-[10px] nf-mono"
              >
                {tick > 0 ? `+${tick}` : tick}
              </text>
            </g>
          );
        })}

        {/* Zero reference fill hint */}
        {points.length > 1 && (
          <polyline
            fill="none"
            stroke="var(--nf-accent)"
            strokeWidth={2.5}
            strokeLinejoin="round"
            strokeLinecap="round"
            points={polyline}
          />
        )}

        {points.map((p) => {
          const isSelected = selectedIndex === p.i;
          const hasTwist = Boolean(p.beat.twist && p.beat.twist.trim().length > 0);
          return (
            <g
              key={p.beat.index}
              className="cursor-pointer"
              onClick={() => onSelectBeat?.(p.i)}
            >
              <line
                x1={p.x}
                x2={p.x}
                y1={zeroY}
                y2={p.y}
                stroke={p.beat.emotion_score >= 0 ? 'var(--nf-jade)' : 'var(--nf-crimson)'}
                strokeOpacity={0.35}
                strokeWidth={2}
              />
              <circle
                cx={p.x}
                cy={p.y}
                r={isSelected ? 7 : hasTwist ? 6 : 4.5}
                fill={hasTwist ? 'var(--nf-amber)' : 'var(--nf-accent)'}
                stroke="var(--nf-surface)"
                strokeWidth={2}
              />
              <text
                x={p.x}
                y={height - 6}
                textAnchor="middle"
                className="fill-[var(--nf-ink-secondary)] text-[10px] nf-mono"
              >
                B{p.i + 1}
              </text>
              <text
                x={p.x}
                y={p.y - 10}
                textAnchor="middle"
                className="fill-[var(--nf-ink)] text-[10px] font-semibold nf-mono"
              >
                {p.beat.emotion_score > 0 ? `+${p.beat.emotion_score}` : p.beat.emotion_score}
              </text>
            </g>
          );
        })}
      </svg>
    </div>
  );
};
