// Formatting helpers: CJK word count, token formatting, currency, rule-152 check

export function countCjkWords(text: string): number {
  if (!text) return 0;
  // Count CJK characters + non-CJK words (excluding whitespace and markdown punctuation)
  const cjk = text.match(/[\u4e00-\u9fff\u3400-\u4dbf]/g)?.length ?? 0;
  const latin = text
    .replace(/[\u4e00-\u9fff\u3400-\u4dbf]/g, ' ')
    .trim()
    .split(/\s+/)
    .filter((w) => /[a-zA-Z0-9]/.test(w)).length;
  return cjk + latin;
}

export function countRule152BlankLines(text: string): number {
  if (!text) return 0;
  const lines = text.split(/\r?\n/);
  let blankBetweenBody = 0;
  for (let i = 1; i < lines.length - 1; i++) {
    if (lines[i].trim() === '' && !lines[i - 1].startsWith('#') && !lines[i + 1].startsWith('#')) {
      blankBetweenBody++;
    }
  }
  return blankBetweenBody;
}

export function formatTokens(n: number | undefined): string {
  if (!n || Number.isNaN(n)) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(Math.round(n));
}

export function formatUsd(amount: number | undefined): string {
  if (!amount || Number.isNaN(amount)) return '$0.00';
  if (amount < 0.01) return `$${amount.toFixed(4)}`;
  return `$${amount.toFixed(2)}`;
}

export function formatPct(ratioOrPct: number | undefined): string {
  if (ratioOrPct === undefined || Number.isNaN(ratioOrPct)) return '0%';
  const pct = ratioOrPct <= 1 && ratioOrPct > 0 ? ratioOrPct * 100 : ratioOrPct;
  return `${pct.toFixed(1)}%`;
}

export function formatDateTime(iso: string | undefined): string {
  if (!iso) return '—';
  try {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString('zh-CN', {
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    });
  } catch {
    return iso;
  }
}

export function chapterStatusLabel(status: string): string {
  switch (status) {
    case 'published_frozen':
      return '已发布冻结';
    case 'finalized':
      return '已定稿';
    case 'draft':
    default:
      return '草稿';
  }
}

export const HOOK_TYPES = [
  '悬念断章 (Cliffhanger)',
  '信息揭晓 (Reveal)',
  '反转打脸 (Reversal)',
  '危机突降 (Crisis Drop)',
  '情感暗涌 (Emotional Echo)',
  '代价显现 (Cost Revealed)',
  '新敌现身 (New Threat)',
  '秘密外泄 (Secret Leak)',
  '倒计时压迫 (Ticking Clock)',
  '抉择困局 (Dilemma)',
  '异象预兆 (Omen)',
  '伏笔初响 (Foreshadow Ping)',
  '余韵留白 (Quiet Afterglow)',
];
