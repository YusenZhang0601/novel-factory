import React from 'react';
import { Lock, CheckCircle2, FileEdit, AlertTriangle, ShieldAlert, Cloud, CloudOff, Loader2, RotateCcw } from 'lucide-react';
import type { ChapterStatus } from '@/types/api';
import type { SaveState } from '@/hooks/useZeroLossDraft';
import { chapterStatusLabel } from '@/utils/format';

export const ChapterStatusBadge: React.FC<{
  status: ChapterStatus;
  testId?: string;
}> = ({ status, testId = 'nf-chapter-status-badge' }) => {
  const styles: Record<ChapterStatus, string> = {
    published_frozen:
      'bg-[var(--nf-frozen-soft)] text-[var(--nf-frozen)] border border-[var(--nf-frozen)]/30',
    finalized:
      'bg-[var(--nf-jade-soft)] text-[var(--nf-jade)] border border-[var(--nf-jade)]/30',
    draft:
      'bg-[var(--nf-amber-soft)] text-[var(--nf-amber)] border border-[var(--nf-amber)]/30',
  };

  const Icon =
    status === 'published_frozen' ? Lock : status === 'finalized' ? CheckCircle2 : FileEdit;

  return (
    <span
      data-testid={testId}
      data-state={status}
      aria-label={`章节状态：${chapterStatusLabel(status)}`}
      className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-medium ${styles[status]}`}
    >
      <Icon className="h-3.5 w-3.5 shrink-0" />
      <span>{chapterStatusLabel(status)}</span>
    </span>
  );
};

export const SaveStateBadge: React.FC<{
  state: SaveState;
  error?: string | null;
  onRetry?: () => void;
  onDiscardRecovered?: () => void;
  testId?: string;
}> = ({ state, error, onRetry, onDiscardRecovered, testId = 'nf-save-state-badge' }) => {
  const map: Record<SaveState, { label: string; cls: string; icon: React.ReactNode }> = {
    saved: {
      label: '已保存',
      cls: 'text-[var(--nf-jade)] bg-[var(--nf-jade-soft)]',
      icon: <Cloud className="h-3.5 w-3.5" />,
    },
    dirty: {
      label: '待保存（本地已备份）',
      cls: 'text-[var(--nf-amber)] bg-[var(--nf-amber-soft)]',
      icon: <FileEdit className="h-3.5 w-3.5" />,
    },
    saving: {
      label: '保存中…',
      cls: 'text-[var(--nf-ink-secondary)] bg-[var(--nf-surface-2)]',
      icon: <Loader2 className="h-3.5 w-3.5 animate-spin" />,
    },
    recovered: {
      label: '已恢复本地草稿',
      cls: 'text-[var(--nf-accent)] bg-[var(--nf-accent-soft)]',
      icon: <RotateCcw className="h-3.5 w-3.5" />,
    },
    error: {
      label: '保存失败（本地已保留）',
      cls: 'text-[var(--nf-crimson)] bg-[var(--nf-crimson-soft)]',
      icon: <CloudOff className="h-3.5 w-3.5" />,
    },
  };

  const info = map[state];
  return (
    <div
      data-testid={testId}
      data-state={state}
      className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-medium ${info.cls}`}
      title={error ?? info.label}
    >
      {info.icon}
      <span>{info.label}</span>
      {state === 'error' && onRetry && (
        <button
          type="button"
          data-testid={`${testId}-retry`}
          aria-label="重试保存"
          onClick={onRetry}
          className="ml-1 underline font-semibold cursor-pointer"
        >
          重试
        </button>
      )}
      {state === 'recovered' && onDiscardRecovered && (
        <button
          type="button"
          data-testid={`${testId}-discard`}
          aria-label="放弃本地恢复草稿并重载服务端版本"
          onClick={onDiscardRecovered}
          className="ml-1 underline font-semibold cursor-pointer"
        >
          用服务端覆盖
        </button>
      )}
    </div>
  );
};

export const SeverityBadge: React.FC<{ severity: 'blocking' | 'advisory' }> = ({ severity }) => {
  if (severity === 'blocking') {
    return (
      <span
        data-state="blocking"
        className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-semibold bg-[var(--nf-crimson-soft)] text-[var(--nf-crimson)]"
      >
        <ShieldAlert className="h-3 w-3" />
        Blocking
      </span>
    );
  }
  return (
    <span
      data-state="advisory"
      className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-semibold bg-[var(--nf-amber-soft)] text-[var(--nf-amber)]"
    >
      <AlertTriangle className="h-3 w-3" />
      Advisory
    </span>
  );
};
